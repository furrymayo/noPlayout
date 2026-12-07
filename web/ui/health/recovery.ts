// Health's Recovery block and metric tiles (UI.md rev 4 §6, §2.9; r4 p.11; m4-wording §2
// "Health"): every cell and note derived from `channels[].recovery` (ADR 0124 §5) and the
// GAP-H1/H3/H6 fields, which render nothing while absent. Durations read "8 min 2 s" / "42 s",
// never "08:02" (UI.md §2.9 wording rules). Pure, table-tested.

import { type Tone, clockTime } from '../health.ts';
import type {
  ChannelHealthView,
  CopyRecord,
  InstanceRecovery,
  OnAirEntry,
  PageLag,
  RecoveryHealth,
  StandbyHealth,
  TimerFlag,
} from '../lib/types.ts';
import { health as W } from '../wording/health.ts';

/** "8 min 2 s" (≥ 1 min), "42 s", "0 s"; hours fold into minutes (never a clock value). */
export function duration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const min = Math.floor(total / 60);
  const s = total % 60;
  return min > 0 ? `${min} min ${s} s` : `${s} s`;
}

/** "0.2 s" / "9 s" for a failover or restore time. */
export function seconds(ms: number): string {
  const s = ms / 1000;
  if (s >= 10) return String(Math.round(s));
  const one = Math.round(s * 10) / 10;
  return Number.isInteger(one) ? String(one) : one.toFixed(1);
}

/** "1,284" */
export function count(n: number): string {
  return n.toLocaleString('en-US');
}

/** The timer's name in words: the engine's label, else its kind (UI.md §2.9: name the timer). */
export function timerName(t: TimerFlag): string {
  if (t.label?.trim()) return t.label.trim();
  return t.kind === 'clock' ? W.TIMER_CLOCK : W.TIMER_TIMED_MESSAGE;
}

/** One timer's wording: "clock up to 8 min 2 s behind" / "timed message may differ". */
export function timerNote(t: TimerFlag): string {
  if (!t.declared) return W.TIMER_UNDECLARED;
  if (t.kind === 'clock' && t.behindMs !== undefined) return `${timerName(t)} up to ${duration(t.behindMs)} behind`;
  return `${timerName(t)} may differ`;
}

export interface StandbyLine {
  tone: Tone;
  text: string;
  /** One line per timer when several are inexact (the hover). */
  lines: string[];
}

/**
 * The standby light's text (UI.md §2.9 table), heading the Recovery block. The per-timer
 * detail needs GAP-H3 `inexact[]`; without it a ready-inexact standby reads "Standby ready ·
 * not exact" (the fact is on the wire, the timer's name is not).
 */
export function standbyLine(standby: StandbyHealth | undefined, graphicName: (instanceId: string) => string | null): StandbyLine | null {
  if (!standby) return null;
  switch (standby.state) {
    case 'off':
      return { tone: 'off', text: W.STANDBY_OFF, lines: [] };
    case 'failed':
      return { tone: 'warn', text: W.STANDBY_FAILED, lines: [] };
    case 'rebuilding':
      return { tone: 'warn', text: standby.eligibility === 'not-ready' && standby.launchFailures > 0 ? W.STANDBY_RESTARTING : W.STANDBY_REBUILDING, lines: [] };
    case 'ready': {
      if (standby.eligibility === 'exact') return { tone: 'ok', text: W.STANDBY_READY, lines: [] };
      const flags = (standby.inexact ?? []).flatMap((i) => {
        const g = graphicName(i.instanceId);
        return i.timers.map((t) => ({ prefix: g ? `${g} ` : '', timer: t }));
      });
      if (flags.length === 0) return { tone: 'warn', text: W.STANDBY_READY_INEXACT_UNKNOWN, lines: [] };
      const lines = flags.map((f) => `${f.prefix}${timerNote(f.timer)}`);
      if (flags.length === 1) {
        const f = flags[0]!;
        const bound = f.timer.kind === 'clock' && f.timer.behindMs !== undefined ? ` ${W.UP_TO(duration(f.timer.behindMs))}` : '';
        return { tone: 'warn', text: `${W.STANDBY_READY_INEXACT(`${f.prefix}${timerName(f.timer)}`)}${bound}`, lines };
      }
      return { tone: 'warn', text: W.STANDBY_READY_SEVERAL(flags.length), lines };
    }
  }
}

export interface Cell {
  text: string;
  amber: boolean;
  /** Hover lines (several timers). */
  lines: string[];
}

/** A "Copy on air" / "Copy in standby" cell (m4-wording §2 Health rows). */
export function copyCell(copy: CopyRecord | undefined, formatTime: (utcMs: number) => string = clockTime): Cell | null {
  if (!copy) return null;
  const at = copy.rebuiltAtUtcMs !== undefined ? formatTime(copy.rebuiltAtUtcMs) : '';
  switch (copy.fidelity) {
    case 'live':
      return { text: W.COPY_LIVE, amber: false, lines: [] };
    case 'checkpointExact':
      return { text: W.COPY_CHECKPOINT, amber: false, lines: [] };
    case 'replayed':
      return { text: W.COPY_REBUILT_EXACT(at), amber: false, lines: [] };
    case 'replayedTimed': {
      const timers = copy.timers ?? [];
      const lines = timers.map(timerNote);
      if (timers.length === 0 || timers.every((t) => !t.declared)) return { text: W.COPY_REBUILT_UNDECLARED(at), amber: true, lines };
      if (timers.length > 1) return { text: W.COPY_REBUILT_SEVERAL(at, timers.length), amber: true, lines };
      const t = timers[0]!;
      if (t.kind === 'clock' && t.behindMs !== undefined) return { text: W.COPY_REBUILT_CLOCK(at, duration(t.behindMs)), amber: true, lines };
      return { text: W.COPY_REBUILT_TIMER(at, timerName(t)), amber: true, lines };
    }
  }
}

/**
 * The cold-restore estimate (UI.md §6 "1,284 actions · ≈ 0.4 s"): the engine reports the
 * journal length only, so the time is `journalLen × MS_PER_ACTION` in one place.
 * TODO(M4-U0-engine): replace with the engine's own estimate when GAP-H3 carries one.
 */
export const MS_PER_ACTION = 0.3;

export function restoreSeconds(journalLen: number): number {
  return (journalLen * MS_PER_ACTION) / 1000;
}

export function restoreCell(journalLen: number): string {
  return W.RESTORE_CELL(count(journalLen), seconds(journalLen * MS_PER_ACTION));
}

/** §2.13.2: a journal over 50,000 entries gets the amber note. */
export const JOURNAL_WARN = 50_000;

export interface RecoveryRow {
  instanceId: string;
  /** "10 Scorebug" (the strip's label), else the layer. */
  label: string;
  graphicName: string;
  layer: number;
  journalLen: number;
  copyOnAir: Cell | null;
  copyInStandby: Cell | null;
  restore: string;
  amber: boolean;
}

/** One row per on-air (not cued) instance, labelled from the playout snapshot's strip entries. */
export function recoveryRows(rec: RecoveryHealth | undefined, onAir: readonly OnAirEntry[], formatTime: (utcMs: number) => string = clockTime): RecoveryRow[] {
  if (!rec) return [];
  const byId = new Map(onAir.map((e) => [e.instanceId, e]));
  return rec.instances
    .filter((i) => !i.cued)
    .map((i) => rowFor(i, byId.get(i.instanceId), formatTime));
}

function rowFor(i: InstanceRecovery, entry: OnAirEntry | undefined, formatTime: (utcMs: number) => string): RecoveryRow {
  const copyOnAir = copyCell(i.copyOnAir, formatTime);
  const copyInStandby = copyCell(i.copyInStandby, formatTime);
  return {
    instanceId: i.instanceId,
    label: entry?.label ?? `Layer ${i.layer}`,
    graphicName: entry?.graphicName ?? entry?.label ?? `Layer ${i.layer}`,
    layer: i.layer,
    journalLen: i.journalLen,
    copyOnAir,
    copyInStandby,
    restore: restoreCell(i.journalLen),
    amber: !!(copyOnAir?.amber || copyInStandby?.amber),
  };
}

/** "Page lag: program 3 ms · standby 4 ms · preview 6 ms" (CEF pages only at first air). */
export function pageLagLine(pages: readonly PageLag[] | undefined): string | null {
  if (!pages?.length) return null;
  const order: [string, string][] = [
    ['program-active', W.PAGE_PROGRAM],
    ['program-standby', W.PAGE_STANDBY],
    ['preview', W.PAGE_PREVIEW],
  ];
  const parts = order.flatMap(([kind, word]) => {
    const p = pages.find((x) => x.page === kind);
    return p && p.lagMs !== undefined ? [`${word} ${W.LAG_MS(Math.round(p.lagMs))}`] : [];
  });
  return parts.length ? W.PAGE_LAG(parts.join(' · ')) : null;
}

/** The amber notes under the table (UI.md §6): long journals, checkpoints, quarantined actions. */
export function recoveryNotes(rec: RecoveryHealth | undefined, rows: readonly RecoveryRow[], warnings: ReadonlyMap<string, string> = new Map(), formatTime: (utcMs: number) => string = clockTime, useUncalibratedEstimate = true): string[] {
  if (!rec) return [];
  const notes: string[] = [];
  for (const row of rows) {
    const engineText = warnings.get(row.instanceId);
    if (engineText) notes.push(engineText.startsWith('▲') ? engineText : `▲ ${engineText}`);
    else if (row.journalLen > JOURNAL_WARN) notes.push(useUncalibratedEstimate ? W.JOURNAL_NOTE(row.graphicName, seconds(row.journalLen * MS_PER_ACTION), count(row.journalLen)) : W.JOURNAL_COUNT_NOTE(row.graphicName, count(row.journalLen)));
    const i = rec.instances.find((x) => x.instanceId === row.instanceId);
    if (i?.checkpoint?.discardedAtUtcMs !== undefined) notes.push(W.CHECKPOINT_DISCARDED(row.graphicName, formatTime(i.checkpoint.discardedAtUtcMs)));
    if (i?.checkpoint?.overdueMs !== undefined) notes.push(W.CHECKPOINT_OVERDUE(row.graphicName, Math.round(i.checkpoint.overdueMs / 1000)));
    if (i?.quarantined) notes.push(W.QUARANTINED(i.quarantined.actionId, row.graphicName));
  }
  return notes;
}

export interface Tile {
  key: 'frameRate' | 'dropped' | 'duplicated' | 'renderTime' | 'memory' | 'restarts' | 'failovers';
  label: string;
  value: string;
  sub: string;
  amber: boolean;
}

export interface CounterBaseline {
  dropped: number;
  duplicated: number;
  restarts?: number;
  failovers?: number;
}

const fpsText = (v: number): string => (Number.isFinite(v) ? (Number.isInteger(v) ? String(v) : v.toFixed(2).replace(/\.?0+$/, '')) : '0');

/**
 * The metric tiles (r4 p.11): Frame rate, Dropped (since reset, last time), Duplicated, and the
 * GAP-H1/H6 tiles only when their fields exist. `baseline` is the client-side Reset counters.
 */
export function metricTiles(ch: ChannelHealthView, baseline: CounterBaseline = { dropped: 0, duplicated: 0 }, formatTime: (utcMs: number) => string = clockTime): Tile[] {
  const dropped = Math.max(0, ch.frames.dropped - baseline.dropped);
  const duplicated = Math.max(0, ch.frames.duplicated - baseline.duplicated);
  const lastDrop = dropped > 0 && ch.frames.last_drop_utc_ms != null ? W.METRIC_LAST(formatTime(ch.frames.last_drop_utc_ms)) : W.METRIC_SINCE_RESET;
  const tiles: Tile[] = [
    { key: 'frameRate', label: W.METRIC_FRAME_RATE, value: fpsText(ch.frames.rate_fps), sub: W.METRIC_OF(fpsText(ch.frames.nominal_fps)), amber: false },
    { key: 'dropped', label: W.METRIC_DROPPED, value: String(dropped), sub: lastDrop, amber: dropped > 0 },
    { key: 'duplicated', label: W.METRIC_DUPLICATED, value: String(duplicated), sub: W.METRIC_SINCE_RESET, amber: false },
  ];
  const paint = ch.renderer?.paintMs;
  if (paint) tiles.push({ key: 'renderTime', label: W.METRIC_RENDER_TIME, value: W.METRIC_MS(paint.avg.toFixed(1)), sub: W.METRIC_AVG_OF(paint.budget.toFixed(1)), amber: paint.avg > paint.budget });
  if (ch.memoryMb !== undefined) tiles.push({ key: 'memory', label: W.METRIC_MEMORY, value: W.METRIC_MB(Math.round(ch.memoryMb)), sub: W.METRIC_RENDERER, amber: false });
  const rec = ch.recovery;
  const restarts = Math.max(0, (rec?.restarts ?? 0) - (baseline.restarts ?? 0));
  const failovers = Math.max(0, (rec?.failovers ?? 0) - (baseline.failovers ?? 0));
  if (rec?.restarts !== undefined) tiles.push({ key: 'restarts', label: W.METRIC_RESTARTS, value: String(restarts), sub: restarts && rec.lastRecovered ? W.METRIC_LAST(formatTime(rec.lastRecovered.atUtcMs)) : W.METRIC_SINCE_RESET, amber: false });
  if (rec?.failovers !== undefined) tiles.push({ key: 'failovers', label: W.METRIC_FAILOVERS, value: String(failovers), sub: failovers && rec.lastFailover ? W.METRIC_LAST(formatTime(rec.lastFailover.atUtcMs)) : W.METRIC_SINCE_RESET, amber: failovers > 0 });
  return tiles;
}
