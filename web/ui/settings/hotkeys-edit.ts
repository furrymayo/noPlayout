// Settings → Hotkeys (UI.md §4, §0.6; ADR 0130 / ADR-D; r3 p.16): the table rows, the
// [Change] capture, the OS-grab note by platform (G6 a) and the Take ID keys table joined to
// the show document. The conflict rule itself lives in `validate.ts` (one home).

import { ALTERNATES, type KeyLike, chordOf, displayChord } from '../lib/hotkeys.ts';
import type { HotkeyAction, RundownItem, TakeIdKey } from '../lib/types.ts';
import { settings as W } from '../wording/settings.ts';

export interface ActionRow {
  action: HotkeyAction;
  label: string;
  sub?: string;
  /** The "Also while typing" cell. */
  typing: string;
}

/** The table as drawn (r3 p.16), in the engine's action order. */
export const ACTION_ROWS: readonly ActionRow[] = [
  { action: 'take', label: W.ACTION_TAKE, typing: displayChord('Ctrl+Space') },
  { action: 'takeAndAdvance', label: W.ACTION_TAKE_AND_ADVANCE, sub: W.ACTION_TAKE_AND_ADVANCE_SUB, typing: W.NO_ALTERNATE },
  { action: 'nextStep', label: W.ACTION_NEXT_STEP, typing: displayChord('Ctrl+Shift+Space') },
  { action: 'out', label: W.ACTION_OUT, typing: W.OUT_TYPING },
  { action: 'clearAll', label: W.ACTION_CLEAR_ALL, typing: W.CLEAR_ALL_TYPING },
  { action: 'selectPrevious', label: W.ACTION_SELECT_PREVIOUS, typing: W.NO_ALTERNATE },
  { action: 'selectNext', label: W.ACTION_SELECT_NEXT, typing: W.NO_ALTERNATE },
  { action: 'sendPending', label: W.ACTION_SEND_PENDING, typing: W.SAME_KEY },
];

/** The chord of a captured keydown, or `null` for a bare modifier (keep waiting). */
export function captureChord(e: KeyLike): string | null {
  return chordOf(e);
}

/** The binding map with `action` set to one chord. */
export function withBinding(
  bindings: Readonly<Record<string, readonly string[]>>,
  action: HotkeyAction,
  chord: string,
): Record<string, string[]> {
  const out = Object.fromEntries(Object.entries(bindings).map(([a, c]) => [a, [...c]]));
  out[action] = [chord];
  return out;
}

/** The chords shown for an action: "Space", "⇧Space"-style display is `displayChord`. */
export function displayBinding(chords: readonly string[] | undefined): string[] {
  return (chords ?? []).map(displayChord);
}

/** G6: the platform note (UI.md §0.6 "Platform gotcha"); the Test box is the detector. */
export function grabNote(platform: string, userAgent = ''): string | null {
  const p = `${platform} ${userAgent}`.toLowerCase();
  if (p.includes('mac')) return W.GRAB_NOTE_MAC;
  if (p.includes('linux') || p.includes('x11')) return W.GRAB_NOTE_LINUX;
  return null;
}

/** The fixed typing-safe alternates, for the note under the key layout. */
export const ALTERNATE_CHORDS = Object.keys(ALTERNATES);

export interface TakeIdKeyRow {
  key: string;
  display: string;
  takeId: number;
  /** "10 · Scorebug", or `null` when no item has that number. */
  item: string | null;
  action: TakeIdKey['action'];
}

/** The Take ID keys table (r3 p.16): each key with its item, "no item 47 in this show" when none. */
export function takeIdKeyRows(keys: readonly TakeIdKey[], items: readonly RundownItem[]): TakeIdKeyRow[] {
  const byTakeId = new Map(items.map((i) => [i.takeId, i]));
  return keys.map((k) => {
    const item = byTakeId.get(k.takeId);
    return {
      key: k.key,
      display: displayChord(k.key),
      takeId: k.takeId,
      item: item ? `${item.takeId} · ${item.name}` : null,
      action: k.action,
    };
  });
}

/** The log level dropdown (m4-wording §2): the engine's levels behind three plain options. */
export type LogOption = 'normal' | 'detailed' | 'everything';

export function logOption(level: string): LogOption {
  if (level === 'trace') return 'everything';
  if (level === 'debug') return 'detailed';
  return 'normal';
}

export function logLevel(option: LogOption): string {
  return option === 'everything' ? 'trace' : option === 'detailed' ? 'debug' : 'info';
}

/** UI scale options (tokens: default 100 %). */
export const UI_SCALES = [0.9, 1, 1.1, 1.25, 1.5] as const;
