// Media commands and this window's announcements. Fetching the shared list is owned by session.
import { untrack } from 'svelte';
import { ApiError, call } from './api.ts';
import { store } from './store.svelte.ts';
import type { MediaEntry, MediaRefreshOutcome } from './types.ts';
import { changedSummary, checkedSummary, displayHost, typedHost } from './media.ts';
import { openDialog, toast } from './ui.svelte.ts';
import { when } from './time.ts';
import { mediaW as W } from '../wording/media.ts';

let requestRead: () => void = () => {};
/** Route completions join the session's coalescer; fields never make a private list request. */
export function registerMediaRead(read: () => void): () => void {
  const previous = requestRead;
  requestRead = read;
  return () => { if (requestRead === read) requestRead = previous; };
}

export function webImageCount(): number {
  return store.media?.media.length ?? (store.health?.playout?.mediaTotal || store.mediaBanner?.total || store.mediaSummary?.total || 0);
}
function onAir(item: string): boolean { return Object.values(store.playout?.channels ?? {}).some(c => c.onAir.some(i => i.itemId === item)); }
function addAir(text: string, item: string): string { return onAir(item) ? `${text} ${W.NEXT_TAKE}` : text; }
function currentTarget(): string { return `${store.generation}:${store.playout?.show?.id ?? store.document?.id ?? ''}`; }
function routeFailure(error: unknown, fallback: string, field?: string): void {
  if (error instanceof ApiError) {
    if (error.kind === 'stale' || error.kind === 'busy' || error.kind === 'tokenRequired') return;
    if ((error.kind === 'notFound' && error.status === 404) || (error.kind === 'conflict' && error.status === 409) || (error.kind === 'invalid' && error.status === 422)) {
      toast(field === undefined ? error.title : W.ACTION_REFUSED(field, error.title), { tone: 'error' });
      return;
    }
  }
  toast(fallback, { tone: 'error' });
}

interface RefreshNotice { before: string | null; field: string; item: string; target: string; sawFetching: boolean }
const pending = new Map<string, RefreshNotice>();
function finishRefresh(entry: MediaEntry, terminalEvent = false): void {
  const notice = pending.get(entry.url);
  if (!notice) return;
  if (notice.target !== currentTarget()) { pending.delete(entry.url); return; }
  if (entry.state === 'fetching') { notice.sawFetching = true; return; }
  const changed = !!notice.before && !!entry.copy?.src && notice.before !== entry.copy.src;
  if (changed) toast(addAir(W.UPDATED(notice.field), notice.item));
  if (changed || notice.sawFetching || terminalEvent) pending.delete(entry.url);
}
/** Per-image Media events also finish unchanged attempts, even if coalescing hides fetching. */
export function mediaCompletion(payload: unknown): void {
  if (!payload || typeof payload !== 'object') return;
  const entry = (payload as { entry?: MediaEntry }).entry;
  if (entry && typeof entry.url === 'string') finishRefresh(entry, true);
}

let consumers = 0;
let stop: (() => void) | null = null;
/** The session owns this observer; isolated mounted surfaces can own it too. One announcement per event. */
export function startMediaNotices(): () => void {
  consumers++;
  if (!stop) {
    let target = currentTarget();
    stop = $effect.root(() => {
      $effect(() => {
        const nextTarget = currentTarget();
        const summary = store.mediaSummary;
        const entries = store.media?.media ?? [];
        untrack(() => {
          if (target !== nextTarget) { target = nextTarget; pending.clear(); }
          for (const entry of entries) finishRefresh(entry);
          if (!summary) return;
          if (summary.trigger === 'showOpen') {
            if (summary.notSaved === 0) { store.mediaBanner = null; toast(`${W.OPEN_SAVED(summary.total)}${changedSummary(summary)}`, { ms: 4000 }); }
            else store.mediaBanner = summary;
          } else {
            toast(checkedSummary(summary));
            store.mediaBanner = summary.notSaved > 0 ? summary : null;
          }
          store.mediaSummary = null;
        });
      });
    });
  }
  let released = false;
  return () => {
    if (released) return;
    released = true;
    if (--consumers === 0) { stop?.(); stop = null; pending.clear(); }
  };
}

export async function checkAllWebImages(): Promise<void> {
  const n = webImageCount();
  if (!n) return;
  toast(W.CHECKING_ALL(n));
  try { await call<MediaRefreshOutcome>('mediaRefresh', { body: {} }); requestRead(); }
  catch (error) { routeFailure(error, W.CHECK_ALL_FAILED); }
}
export async function refreshWebImage(entry: MediaEntry, field: string, item: string): Promise<void> {
  if (entry.state === 'fetching' || entry.category === 'blockedAddress') return;
  const notice: RefreshNotice = { before: entry.copy?.src ?? null, field, item, target: currentTarget(), sawFetching: false };
  pending.set(entry.url, notice);
  try { await call<MediaRefreshOutcome>('mediaRefresh', { body: { url: entry.url } }); requestRead(); }
  catch (error) { if (pending.get(entry.url) === notice) pending.delete(entry.url); routeFailure(error, W.REFRESH_FAILED(field), field); }
}
export async function usePreviousImage(entry: MediaEntry, field: string, item: string): Promise<void> {
  if (!entry.previous) return;
  const target = currentTarget();
  try {
    const r = await call<MediaEntry>('mediaUsePrevious', { body: { url: entry.url } });
    if (target !== currentTarget() || !r.body.copy) return;
    // The swap route returns the engine's committed entry. Some engine versions emit no Media
    // event for this action; don't leave the reversible button and thumbnail showing the old copy.
    store.mediaRevision += 1;
    if (store.media) {
      const media = store.media.media.map(e => e.url === r.body.url ? r.body : e);
      store.media = { media, notSaved: media.filter(e => !e.copy).length };
    }
    const time = r.body.copy.fetchedAt;
    const newer = time > (entry.copy?.fetchedAt ?? time);
    toast(addAir(newer ? W.NEWER_USED(field, when(time)) : W.PREVIOUS_USED(field, when(time)), item));
  } catch (error) { routeFailure(error, W.SWITCH_FAILED(field), field); }
}
export async function allowWebImage(entry: MediaEntry, field: string): Promise<void> {
  const raw = entry.approvalHost;
  const host = raw ? displayHost(raw) : null;
  if (!store.engine.token || !raw || !host) { toast(host ? W.REMOTE(host) : W.REMOTE_UNKNOWN, { tone: 'warn' }); return; }
  const target = currentTarget(), token = store.engine.token;
  const result = await openDialog({
    title: W.ALLOW_TITLE(host),
    body: [typedHost(entry.url) !== raw.toLowerCase() ? W.ALLOW_REDIRECT(host) : W.ALLOW_BODY(host), W.ALLOW_SCOPE],
    buttons: [{ id: 'cancel', label: W.CANCEL, isDefault: true }, { id: 'allow', label: W.ALLOW_BUTTON(host) }],
    cancelId: 'cancel',
  });
  if (result.button !== 'allow' || target !== currentTarget() || token !== store.engine.token) return;
  try {
    await call('mediaLanApprove', { body: { host: raw } });
    if (target === currentTarget()) { toast(W.ALLOWED(host, field)); store.mediaRevision += 1; requestRead(); }
  } catch (error) {
    if (error instanceof ApiError && error.status === 403) toast(error.title, { tone: 'warn' });
    else routeFailure(error, W.ALLOW_FAILED(host));
  }
}
