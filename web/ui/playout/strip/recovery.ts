// Recovery at first air as the strip, tabs, monitors and toasts show it (UI.md rev 4 §2.9,
// §2.5; ADR 0133): every text is derived here from the health frame's `channels[].recovery`
// (D2 + GAP-H1…H4) and the playout snapshot's on-air entries, so the light's text and hover,
// the chip notes, the tab ▲, the failover toast and the Program overlays come from one
// structure. Pure: no store, no DOM; times come in as `Date`/Unix ms and go out as words.

import { when } from '../../lib/time.ts';
import type {
  ChannelHealthView,
  InstanceRecovery,
  OnAirEntry,
  RecoveryHealth,
  TimerFlag,
} from '../../lib/types.ts';
import type { ToastTone } from '../../lib/ui.svelte.ts';
import { duration, recovery as W, seconds } from '../../wording/recovery.ts';

/** "Scorebug" from "10 Scorebug"; "Basketball – Scorebug" from "API: Basketball – Scorebug". */
export function entryName(e: Pick<OnAirEntry, 'label' | 'takeId' | 'graphicName'>): string {
  const label = e.label ?? '';
  if (e.takeId !== undefined && label.startsWith(`${e.takeId} `)) return label.slice(String(e.takeId).length + 1);
  if (label.startsWith('API: ')) return label.slice(5);
  return label || e.graphicName;
}

export interface NoteContext {
  channelName: string;
  /** `recovery.lastFailover.atUtcMs`; absent → the sentence drops the time. */
  switchedAt?: number | null;
  now: Date;
  /** The manifest's action name for a quarantined action id (falls back to the id). */
  actionName: (actionId: string) => string;
}

export type NoteKind = 'clock' | 'timer' | 'undeclared' | 'quarantined';

/** One On-air note on a chip (§2.9 "On-air notes"): the tag and the click card's content. */
export interface Note {
  kind: NoteKind;
  /** The chip tag ("▲ clock may be up to 8 min 2 s behind"). */
  tag: string;
  /** The shorter tag used when the chip carries several notes. */
  shortTag: string;
  title: string;
  /** Paragraphs of the card, in order. */
  body: string[];
  now?: string;
  inBreak?: string;
  /** The boxed sentence under the body (clock notes). */
  box?: string;
  /** Offer `[ Set clock… ]` (a pinned-action form) on the card. */
  setClock: boolean;
  timer?: TimerFlag;
}

function switchedLine(ctx: NoteContext): string {
  return ctx.switchedAt ? W.NOTE_SWITCHED(ctx.channelName, when(ctx.switchedAt, ctx.now)) : W.NOTE_SWITCHED_NO_TIME(ctx.channelName);
}

function timerNote(name: string, t: TimerFlag, ctx: NoteContext): Note {
  const timer = t.label || (t.kind === 'clock' ? 'clock' : 'timer');
  if (!t.declared) {
    const age = t.replayAgeMs !== undefined ? duration(t.replayAgeMs) : null;
    return {
      kind: 'undeclared',
      tag: W.NOTE_UNDECLARED,
      shortTag: W.NOTE_UNDECLARED,
      title: W.NOTE_TITLE_UNDECLARED(name),
      body: [switchedLine(ctx), age ? W.NOTE_UNDECLARED_BODY(name, age) : W.NOTE_UNDECLARED_BODY_NO_AGE],
      setClock: false,
      timer: t,
    };
  }
  if (t.kind === 'clock' && t.behindMs !== undefined) {
    const bound = duration(t.behindMs);
    return {
      kind: 'clock',
      tag: W.NOTE_CLOCK(timer, bound),
      shortTag: W.NOTE_CLOCK_SHORT(timer, bound),
      title: W.NOTE_TITLE_CLOCK(name, timer, bound),
      body: [switchedLine(ctx), W.NOTE_CLOCK_BODY(name, bound)],
      now: W.NOTE_CLOCK_NOW,
      inBreak: W.NOTE_CLOCK_BREAK(name),
      box: W.NOTE_CLOCK_BOX(name),
      setClock: true,
      timer: t,
    };
  }
  return {
    kind: 'timer',
    tag: W.NOTE_TIMER(timer),
    shortTag: W.NOTE_TIMER(timer),
    title: W.NOTE_TITLE_TIMER(name, timer),
    body: [switchedLine(ctx), W.NOTE_TIMER_BODY(name, timer)],
    setClock: false,
    timer: t,
  };
}

/** The notes for one on-air entry from its recovery record; `[]` for an exact copy or no data. */
export function notesFor(entry: OnAirEntry, rec: InstanceRecovery | undefined, ctx: NoteContext): Note[] {
  if (!rec) return [];
  const name = entryName(entry);
  const notes: Note[] = [];
  const copy = rec.copyOnAir;
  if (copy && copy.fidelity === 'replayedTimed') {
    for (const t of copy.timers ?? []) notes.push(timerNote(name, t, ctx));
  }
  if (rec.quarantined) {
    const action = ctx.actionName(rec.quarantined.actionId);
    notes.push({
      kind: 'quarantined',
      tag: W.NOTE_QUARANTINED(action),
      shortTag: W.NOTE_QUARANTINED(action),
      title: W.NOTE_TITLE_QUARANTINED(name, action),
      body: [switchedLine(ctx), W.NOTE_QUARANTINED_BODY(name, action)],
      setClock: false,
    });
  }
  return notes;
}

/** What the chip shows: the first tag (short form when there are more) and "+n". */
export function chipTags(notes: Note[]): { first: string; more: string | null } {
  const first = notes[0];
  if (!first) return { first: '', more: null };
  if (notes.length === 1) return { first: first.tag, more: null };
  return { first: first.shortTag, more: W.NOTE_MORE(notes.length - 1) };
}

// ---- Standby light -----------------------------------------------------------------------

export type LightTone = 'ok' | 'warn' | 'off';

export interface StandbyLight {
  tone: LightTone;
  glyph: '●' | '▲' | '○';
  text: string;
  hover: { title: string; lines: string[]; small?: string };
}

export interface StandbyContext {
  channelName: string;
  /** The channel's on-air entries, to name the graphics behind `standby.inexact[]`. */
  onAir: OnAirEntry[];
  now: Date;
}

interface Inexact {
  name: string;
  timer: TimerFlag;
}

function inexactTimers(r: RecoveryHealth, onAir: OnAirEntry[]): Inexact[] {
  const out: Inexact[] = [];
  for (const i of r.standby.inexact ?? []) {
    const e = onAir.find((x) => x.instanceId === i.instanceId);
    const name = e ? entryName(e) : null;
    for (const timer of i.timers ?? []) {
      out.push({ name: name ?? (timer.label || 'graphic'), timer });
    }
  }
  return out;
}

function timerWord(t: TimerFlag): string {
  return t.label || (t.kind === 'clock' ? 'clock' : 'timer');
}

/** The strip's standby light for a channel; `null` when the engine reports no recovery block. */
export function standbyLight(ch: ChannelHealthView | undefined, ctx: StandbyContext): StandbyLight | null {
  const r = ch?.recovery;
  if (!r) return null;
  const c = ctx.channelName;
  const switchedAt = r.lastFailover?.atUtcMs;
  const at = switchedAt ? when(switchedAt, ctx.now) : null;
  switch (r.standby.state) {
    case 'off':
      return { tone: 'off', glyph: '○', text: W.STANDBY_OFF, hover: { title: W.STANDBY_OFF, lines: [W.STANDBY_HOVER_OFF(c)] } };
    case 'failed':
      return {
        tone: 'warn',
        glyph: '▲',
        text: W.STANDBY_FAILED,
        hover: { title: W.STANDBY_FAILED, lines: [W.STANDBY_HOVER_FAILED(c, r.standby.launchFailures)] },
      };
    case 'rebuilding':
      return {
        tone: 'warn',
        glyph: '▲',
        text: W.STANDBY_REBUILDING,
        hover: {
          title: W.STANDBY_REBUILDING,
          lines: [at ? W.STANDBY_HOVER_REBUILDING(c, at) : W.STANDBY_HOVER_REBUILDING_NO_TIME(c)],
        },
      };
    case 'ready':
      break;
  }
  if (r.standby.eligibility === 'not-ready') {
    return {
      tone: 'warn',
      glyph: '▲',
      text: W.STANDBY_NOT_READY,
      hover: { title: W.STANDBY_NOT_READY, lines: [W.STANDBY_HOVER_NOT_READY(c)] },
    };
  }
  if (r.standby.eligibility === 'exact') {
    return { tone: 'ok', glyph: '●', text: W.STANDBY_READY, hover: { title: W.STANDBY_READY, lines: [W.STANDBY_HOVER_READY(c)] } };
  }
  // ready-inexact: name the timers (one, or a count), one hover line per timer, the fix once.
  const timers = inexactTimers(r, ctx.onAir);
  const why = at ? W.STANDBY_HOVER_WHY(c, at) : W.STANDBY_HOVER_WHY_NO_TIME;
  if (timers.length === 0) {
    return {
      tone: 'warn',
      glyph: '▲',
      text: W.STANDBY_READY_INEXACT,
      hover: { title: W.STANDBY_READY_INEXACT, lines: [W.STANDBY_HOVER_INEXACT_LEAD(c), why], small: W.STANDBY_HOVER_EDITOR },
    };
  }
  const lineFor = (x: Inexact): string => {
    const t = x.timer;
    if (!t.declared) return W.STANDBY_HOVER_UNDECLARED_LINE(x.name);
    if (t.kind === 'clock' && t.behindMs !== undefined) return W.STANDBY_HOVER_CLOCK_LINE(x.name, duration(t.behindMs));
    return W.STANDBY_HOVER_TIMER_LINE(x.name, timerWord(t));
  };
  const anyClock = timers.some((x) => x.timer.kind === 'clock' && x.timer.declared);
  const fixName = (timers.find((x) => x.timer.kind === 'clock') ?? timers[0]!).name;
  const fix = anyClock ? W.STANDBY_HOVER_FIX(fixName) : W.STANDBY_HOVER_FIX_TIMER(fixName);
  if (timers.length === 1) {
    const [x] = timers as [Inexact];
    return {
      tone: 'warn',
      glyph: '▲',
      text: W.STANDBY_READY_INEXACT_ONE(x.name, timerWord(x.timer)),
      hover: {
        title: W.STANDBY_HOVER_INEXACT_TITLE(x.name, timerWord(x.timer)),
        lines: [`${W.STANDBY_HOVER_INEXACT_LEAD(c)} ${lineFor(x)}`, why, fix],
        small: W.STANDBY_HOVER_EDITOR,
      },
    };
  }
  return {
    tone: 'warn',
    glyph: '▲',
    text: W.STANDBY_READY_INEXACT_MANY(timers.length),
    hover: {
      title: W.STANDBY_HOVER_INEXACT_TITLE_MANY(timers.length),
      lines: [W.STANDBY_HOVER_INEXACT_LEAD(c), ...timers.map(lineFor), why, fix],
      small: W.STANDBY_HOVER_EDITOR,
    },
  };
}

/** The channel tab carries ▲ whenever the standby light is amber (§2.9). */
export function tabWarns(light: StandbyLight | null): boolean {
  return light?.tone === 'warn';
}

// ---- Program overlays and the strip line --------------------------------------------------

export type ProgramOverlay = 'cantDraw' | 'restoring' | null;

/** "Renderer can't draw" (red) wins over the cold-restore amber overlay (§2.9, §2.5). */
export function programOverlay(r: RecoveryHealth | undefined): ProgramOverlay {
  if (!r) return null;
  if (r.cantDraw) return 'cantDraw';
  if (r.restoring) return 'restoring';
  return null;
}

/** The strip-level "NDI output restarted" line for 60 s after the recycle (GAP-H4), else `null`. */
export function ndiRestartLine(ch: ChannelHealthView | undefined, now: Date): string | null {
  const at = ch?.output?.lastRestart?.atUtcMs;
  if (at === undefined) return null;
  if (now.getTime() - at >= W.NDI_RESTARTED_MS) return null;
  return W.NDI_RESTARTED(when(at, now));
}

// ---- Toasts from health changes -------------------------------------------------------------

export interface ToastSpec {
  text: string;
  tone: ToastTone;
  ms: number;
  lines: string[];
}

export interface WatchContext {
  names: (channelId: string) => string;
  onAir: (channelId: string) => OnAirEntry[];
  now: Date;
  actionName: (actionId: string) => string;
}

/** The per-timer lines of the failover / recovered toasts, from the on-air copies. */
function timerLines(r: RecoveryHealth, onAir: OnAirEntry[]): string[] {
  const lines: string[] = [];
  for (const inst of r.instances) {
    const copy = inst.copyOnAir;
    if (!copy || copy.fidelity !== 'replayedTimed') continue;
    const e = onAir.find((x) => x.instanceId === inst.instanceId);
    const name = e ? entryName(e) : null;
    for (const t of copy.timers ?? []) {
      const graphic = name ?? t.label;
      if (!t.declared) lines.push(W.FAILOVER_UNDECLARED_LINE(graphic));
      else if (t.kind === 'clock' && t.behindMs !== undefined)
        lines.push(W.FAILOVER_CLOCK_LINE(graphic, timerWord(t), duration(t.behindMs)));
      else lines.push(W.FAILOVER_TIMER_LINE(graphic, timerWord(t)));
    }
  }
  return lines;
}

/**
 * Remembers each channel's last failover / recovery time and reports the toasts a new health
 * frame earns: the 8 s amber failover toast and the 5 s "recovered at" toast, each once. The
 * first observation of a channel only records (a reload is not a failover).
 */
export class RecoveryWatcher {
  private seen = new Map<string, { failover?: number; recovered?: number }>();

  observe(channels: ChannelHealthView[] | undefined, ctx: WatchContext): ToastSpec[] {
    const out: ToastSpec[] = [];
    for (const ch of channels ?? []) {
      const r = ch.recovery;
      if (!r) continue;
      const failover = r.lastFailover?.atUtcMs;
      const recovered = r.lastRecovered?.atUtcMs;
      const prev = this.seen.get(ch.id);
      this.seen.set(ch.id, { failover, recovered });
      if (!prev) continue;
      const name = ctx.names(ch.id);
      const onAir = ctx.onAir(ch.id);
      if (failover !== undefined && failover !== prev.failover && r.lastFailover?.kind === 'warm') {
        const lines = timerLines(r, onAir);
        const head = W.FAILOVER_TOAST(name, when(failover, ctx.now), seconds(r.lastFailover.durationMs));
        out.push({
          tone: 'warn',
          ms: W.FAILOVER_TOAST_MS,
          text: `${head} ${lines.length ? W.FAILOVER_EXACT : W.FAILOVER_ALL_EXACT}`,
          lines: [...lines, W.FAILOVER_TAIL],
        });
      }
      if (recovered !== undefined && recovered !== prev.recovered) {
        out.push({
          tone: 'ok',
          ms: W.RECOVERED_TOAST_MS,
          text: W.RECOVERED_TOAST(name, when(recovered, ctx.now)),
          lines: timerLines(r, onAir),
        });
      }
    }
    return out;
  }
}
