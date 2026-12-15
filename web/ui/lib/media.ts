// D-064 presentation rules. No network work or on-air mutation belongs here.
import type { ChannelPlayout, EventFrame, MediaCopy, MediaEntry, MediaErrorCategory, MediaSummary, OnAirHold, VariableView } from './types.ts';
import { when } from './time.ts';
import { mediaW as W } from '../wording/media.ts';

/** Held-image differences can end on TAKE/OUT without any image being fetched. Ignore step/phase-only frames. */
export function mediaAirIdentity(channels: Record<string, ChannelPlayout> = {}): string {
  return JSON.stringify(Object.entries(channels).sort(([a], [b]) => a.localeCompare(b)).flatMap(([channel, c]) =>
    c.onAir.map(i => [channel, i.instanceId, i.generation, i.takeSeq, i.itemId])));
}

/** Image URLs can come from text variables without a show event or a fetch completion.
 * Inspect just the changed variable; clocks/numbers never scan the show or ask for media. */
export function mediaVariableChange(frame: EventFrame, previous: ReadonlyMap<string, VariableView>): boolean {
  if (!['variableChanged', 'variableDeleted', 'variables'].includes(frame.kind) || !frame.payload || typeof frame.payload !== 'object') return false;
  const p = frame.payload as { id?: string; variable?: VariableView; variables?: VariableView[] };
  const webText = (v: VariableView | undefined) => v?.type === 'text' && !!normalizeWebAddress(v.value);
  if (frame.kind === 'variables') return (p.variables ?? []).some(webText) || [...previous.values()].some(webText);
  return webText(p.variable) || webText(p.id ? previous.get(p.id) : undefined);
}

export function normalizeWebAddress(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  try { const url = new URL(value); return url.protocol === 'http:' || url.protocol === 'https:' ? url.href : null; }
  catch { return null; }
}

/** Display only. Approval requests always use the original approvalHost, including its port. */
export function displayHost(host: string): string { return host.toLowerCase().replace(/:(80|443)$/, ''); }
export function typedHost(url: string): string | null {
  try { const u = new URL(url); return `${u.hostname.toLowerCase().replace(/\.$/, '')}:${u.port || (u.protocol === 'https:' ? '443' : '80')}`; }
  catch { return null; }
}

/** Do not let a wire value turn the optional thumbnail into a hot-link, traversal or query. */
export function copyUrl(src: unknown, origin: string | null): string | null {
  return origin && typeof src === 'string' && /^\/media\/[0-9a-f]{64}\.(png|jpg|gif|webp|avif|svg)$/.test(src)
    ? `${origin.replace(/\/$/, '')}${src}` : null;
}

export function fieldMedia(entries: readonly MediaEntry[], item: string, key: string, value: unknown): MediaEntry | null {
  const url = normalizeWebAddress(value);
  if (!url) return null;
  return entries.find(e => e.url === url && (Array.isArray(e.fields) ? e.fields.some(f => f.item === item && f.key === key) : true)) ?? null;
}

export function imageSize(bytes: number): string {
  return bytes >= 1024 * 1024 ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : `${Math.round(bytes / 1024)} KB`;
}
const TYPES = { png: 'PNG', jpeg: 'JPEG', gif: 'GIF', webp: 'WebP', avif: 'AVIF', svg: 'SVG' } as const;
export function copyDetails(copy: MediaCopy, checkedAt: number | null): string {
  return W.SAVED(TYPES[copy.mediaType], imageSize(copy.bytes), copy.width, copy.height, when(Math.max(copy.fetchedAt, checkedAt ?? 0)));
}
export function mediaReason(category: MediaErrorCategory, host: string | null): string {
  return category === 'lanNotApproved' ? host ? W.REASONS.lanNotApproved(displayHost(host)) : W.REMOTE_UNKNOWN : W.REASONS[category];
}
function mediaHelp(category: MediaErrorCategory, host: string | null): string {
  return category === 'lanNotApproved' ? host ? W.HELP.lanNotApproved(displayHost(host)) : W.REMOTE_UNKNOWN : W.HELP[category];
}
export function onAirLine(hold: OnAirHold | null | undefined): string | null {
  if (!hold) return null;
  if (hold.held === 'none' && hold.next === 'copy') return W.AIR_BLANK_COPY;
  if (hold.held === 'none' && hold.next === 'web') return W.AIR_BLANK_WEB;
  if (hold.next === 'none') return W.AIR_NONE;
  if (hold.held === 'web' && hold.next === 'copy') return W.AIR_WEB;
  if (hold.held === 'copy' && hold.next === 'copy' && hold.heldFetchedAt !== null) return W.AIR_COPY(when(hold.heldFetchedAt));
  return W.AIR_UNKNOWN;
}
export function mediaStatus(entry: MediaEntry | null, hold: OnAirHold | null = null): { text: string; help: string; tone: 'ok' | 'muted' | 'warn' | 'error'; glyph: string; second: string | null; secondTone: 'error' | null } {
  let text: string = W.NOT_SAVED, help = '', tone: 'ok' | 'muted' | 'warn' | 'error' = 'warn';
  if (entry?.state === 'fetching') { text = entry.copy ? W.CHECKING : W.SAVING; tone = 'muted'; }
  else if (entry?.category || entry?.state === 'unreachableUsingCopy' || entry?.state === 'refused' || entry?.blanked) {
    const category = entry.category ?? (entry.blanked || entry.state === 'refused' ? 'blockedAddress' : 'unreachable');
    text = `${mediaReason(category, entry.approvalHost)} ${entry.blanked ? W.BLANKED : entry.copy ? W.USING_COPY(when(entry.copy.fetchedAt)) : W.WEB}`;
    help = mediaHelp(category, entry.approvalHost);
    tone = entry.blanked ? 'error' : 'warn';
  } else if (entry?.changedAtOpen) text = W.CHANGED;
  else if (entry?.copy) { text = copyDetails(entry.copy, entry.checkedAt); tone = 'ok'; }
  else if (entry?.pinLimit) text = W.PIN_LIMIT;
  const second = onAirLine(hold) ?? (entry?.large && entry.copy ? W.LARGE(entry.copy.width, entry.copy.height) : null);
  const secondTone = hold?.held === 'none' && (hold.next === 'copy' || hold.next === 'web') ? 'error' : null;
  return { text, help, tone, glyph: tone === 'error' ? '● !' : tone === 'warn' ? '▲' : tone === 'muted' ? '⟳' : '●', second, secondTone };
}

export interface MediaRowTag { tone: 'error' | 'warn'; hover: string }
/** One index per media-list change, not a request or a scan per row. D64-24…26. */
export function mediaTags(entries: readonly MediaEntry[], label: (item: string, key: string) => string): Map<string, MediaRowTag> {
  const index = new Map<string, MediaRowTag>();
  for (const entry of entries) {
    if (!entry.blanked && entry.copy) continue;
    const fields = entry.fields ?? entry.items.map(item => ({ item, key: '' }));
    for (const use of fields) {
      const field = label(use.item, use.key) || W.TAG;
      const line = entry.blanked ? W.TAG_BLANKED(field, mediaReason(entry.category ?? 'blockedAddress', entry.approvalHost)) : W.TAG_NOT_SAVED(field);
      const before = index.get(use.item);
      index.set(use.item, { tone: entry.blanked || before?.tone === 'error' ? 'error' : 'warn', hover: before ? `${before.hover}\n${line}` : line });
    }
  }
  return index;
}

/** Summary events are a boundary: ignore malformed payloads rather than announcing made-up totals. */
export function mediaSummary(payload: unknown): MediaSummary | null {
  if (!payload || typeof payload !== 'object') return null;
  const s = (payload as { summary?: MediaSummary }).summary;
  if (!s || (s.trigger !== 'showOpen' && s.trigger !== 'checkAll')) return null;
  const keys = ['total', 'saved', 'notSaved', 'blanked', 'changed', 'failedKeptCopy'] as const;
  return keys.every(k => Number.isSafeInteger(s[k]) && s[k] >= 0) && s.total > 0 ? s : null;
}
export function changedSummary(s: MediaSummary): string { return s.changed > 0 ? ` ${W.OPEN_CHANGED(s.changed)}` : ''; }
export function summaryBanner(s: MediaSummary): string {
  return `${W.OPEN_NOT_SAVED(s.notSaved, s.total)}${s.blanked > 0 ? ` ${W.OPEN_BLANKED(s.blanked)}` : ''}${changedSummary(s)}`;
}
export function checkedSummary(s: MediaSummary): string {
  const clauses = [s.changed ? W.CHECKED_CHANGED(s.changed) : '', s.failedKeptCopy ? W.CHECKED_KEPT(s.failedKeptCopy) : '', s.notSaved ? W.CHECKED_NOT_SAVED(s.notSaved) : ''].filter(Boolean);
  return clauses.length ? W.CHECKED(s.total, clauses.join(', ')) : W.CHECKED_SAVED(s.total);
}

/** Health's existing wire warning is plain text, potentially several field warnings joined.
 * Recognize only the two canonical blank-on-air sentences; keep other recovery notes as built. */
export function mediaHealthNote(note: string): { text: string; tone: 'warn' | 'error' } {
  const blank = note.includes(`: ${W.AIR_BLANK_COPY}`) || note.includes(`: ${W.AIR_BLANK_WEB}`);
  return { text: blank ? `● ! ${note.replace(/^▲ /, '')}` : note, tone: blank ? 'error' : 'warn' };
}
