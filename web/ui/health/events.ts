// Health's Events list (UI.md §6; r3 p.22): the engine's ring (`health.events[]`, GAP-H7) when
// it exists, plus a session ring the UI derives from consecutive health frames until then
// (settings applied / rejected / degraded, unknown Take IDs, standby and failover changes,
// port conflicts, runtime found, RossTalk state). Newest first, last 50. Pure `observe()`
// so the derivation is table-tested; `ring.svelte.ts` feeds it from the store.

import type { HealthEvent, HealthView, ListenerStatus, SettingsStatus } from '../lib/types.ts';
import { health as W } from '../wording/health.ts';
import { seconds, standbyLine } from './recovery.ts';

export const RING_SIZE = 50;

export interface Observed {
  health: HealthView | null;
  settingsRev: number | null;
  settingsStatus: SettingsStatus | null;
}

const failedReason = (l: ListenerStatus | null | undefined): string | null =>
  l && typeof l === 'object' && 'failed' in l ? l.failed.reason : null;

/** The events that `next` shows over `prev` (one frame's worth), oldest first. */
export function observe(prev: Observed, next: Observed, now: number, channelName: (id: string) => string): HealthEvent[] {
  const out: HealthEvent[] = [];
  const at = now;
  if (prev.settingsRev !== null && next.settingsRev !== null && next.settingsRev > prev.settingsRev) {
    out.push({ atUtcMs: at, tone: 'ok', text: W.EVENT_SETTINGS_APPLIED });
  }
  const prevRejected = prev.settingsStatus?.rejected.length ?? 0;
  const nextRejected = next.settingsStatus?.rejected ?? [];
  if (nextRejected.length > prevRejected) {
    for (const r of nextRejected.slice(prevRejected)) out.push({ atUtcMs: at, tone: 'error', text: W.EVENT_SETTINGS_REJECTED(r.reason) });
  }
  if ((prev.settingsStatus?.degraded.length ?? 0) === 0 && (next.settingsStatus?.degraded.length ?? 0) > 0) {
    out.push({ atUtcMs: at, tone: 'error', text: W.EVENT_DEGRADED });
  }
  const h = next.health;
  const p = prev.health;
  if (!h) return out;
  // Unknown Take IDs: the engine lists them newest last.
  const seen = new Set((p?.playout?.unknownTakeIds ?? []).map((u) => `${u.takeId}@${u.atUtcMs}`));
  for (const u of h.playout?.unknownTakeIds ?? []) {
    if (!seen.has(`${u.takeId}@${u.atUtcMs}`)) out.push({ atUtcMs: u.atUtcMs, tone: 'warn', text: W.EVENT_UNKNOWN_TAKE_ID(u.takeId) });
  }
  // The API listener's port.
  const reason = failedReason(h.listener);
  if (reason && reason !== failedReason(p?.listener)) out.push({ atUtcMs: at, tone: 'error', text: W.EVENT_PORT_IN_USE(reason) });
  // The NDI runtime found after Check again.
  if (p?.ndi?.runtime.state === 'missing' && h.ndi?.runtime.state === 'ok') out.push({ atUtcMs: at, tone: 'ok', text: W.EVENT_RUNTIME_FOUND });
  // RossTalk listener state.
  if (h.rosstalk && h.rosstalk.state !== p?.rosstalk?.state) {
    if (h.rosstalk.state === 'listening') out.push({ atUtcMs: at, tone: 'ok', text: W.EVENT_ROSSTALK_ON(h.rosstalk.port) });
    else if (h.rosstalk.state === 'failed') out.push({ atUtcMs: at, tone: 'error', text: W.EVENT_ROSSTALK_FAILED(h.rosstalk.reason ?? '') });
  }
  // Per channel: failovers, restarts, standby state, output recycles, can't draw.
  for (const ch of h.channels ?? []) {
    const name = channelName(ch.id);
    const before = p?.channels?.find((c) => c.id === ch.id);
    const rec = ch.recovery;
    const was = before?.recovery;
    if (!rec) continue;
    if (rec.lastFailover && rec.lastFailover.atUtcMs !== was?.lastFailover?.atUtcMs) {
      out.push({ atUtcMs: rec.lastFailover.atUtcMs, tone: 'warn', text: W.EVENT_FAILOVER(name, seconds(rec.lastFailover.durationMs), rec.lastFailover.reason) });
    }
    if (rec.restarts !== undefined && was?.restarts !== undefined && rec.restarts > was.restarts) {
      out.push({ atUtcMs: rec.lastRecovered?.atUtcMs ?? at, tone: 'warn', text: W.EVENT_RENDERER_RESTARTED(name) });
    }
    const line = standbyLine(rec.standby, () => null);
    const wasLine = standbyLine(was?.standby, () => null);
    if (line && wasLine && line.text !== wasLine.text && rec.standby.state === 'ready') {
      out.push({ atUtcMs: at, tone: line.tone === 'warn' ? 'warn' : 'ok', text: line.tone === 'warn' ? W.EVENT_STANDBY_INEXACT(name, line.lines.join(', ') || line.text) : W.EVENT_STANDBY_READY(name) });
    }
    const restart = ch.output?.lastRestart;
    if (restart && restart.atUtcMs !== before?.output?.lastRestart?.atUtcMs) {
      out.push({ atUtcMs: restart.atUtcMs, tone: 'warn', text: W.EVENT_OUTPUT_RESTARTED(restart.reason) });
    }
    if (rec.cantDraw && !was?.cantDraw) out.push({ atUtcMs: at, tone: 'error', text: W.EVENT_CANT_DRAW(name, rec.tries ?? 0) });
  }
  return out;
}

/** Push onto a newest-first ring capped at `RING_SIZE`. */
export function pushEvents(ring: readonly HealthEvent[], events: readonly HealthEvent[]): HealthEvent[] {
  if (events.length === 0) return [...ring];
  return [...[...events].reverse(), ...ring].slice(0, RING_SIZE);
}

/** What the list shows: the engine's ring when present (newest first), else the session ring. */
export function eventsToShow(health: HealthView | null, session: readonly HealthEvent[]): HealthEvent[] {
  const engine = health?.events;
  if (engine && engine.length > 0) return [...engine].sort((a, b) => b.atUtcMs - a.atUtcMs).slice(0, RING_SIZE);
  return [...session];
}
