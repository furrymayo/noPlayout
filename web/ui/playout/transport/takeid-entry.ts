// Take ID entry (ADR 0130 / ADR-D): the pure state machine behind the "CUE BY TAKE ID" zone,
// implementing UI.md §2.7's key table and the tokens' zone states. Nothing here talks to the
// engine: each key returns the next state and an *effect* the caller performs (cue, take, out,
// select); "Space with digits pending" and "Enter on an unknown number" send nothing.

import { takeid as W } from '../../wording/takeid.ts';

/** Zone states (tokens "Take ID zone"): Empty · Typing · Space pressed · Just cued · Unknown. */
export type EntryStatus = 'empty' | 'typing' | 'spaceIgnored' | 'cued' | 'unknown';

export interface EntryState {
  status: EntryStatus;
  /** Pending digits as typed (max 4); empty unless typing / spaceIgnored / unknown. */
  digits: string;
  /** The number just cued (status `cued`). */
  cued: number | null;
}

export interface Match {
  takeId: number;
  itemId: string;
  name: string;
}

/** `takeId → item` from the show document (rebuilt by the caller when the document changes). */
export type Lookup = (takeId: number) => Match | null;

export type Effect =
  | { kind: 'none' }
  /** Enter on a matching number: the caller POSTs `takeid_cue`. */
  | { kind: 'cue'; takeId: number; itemId: string }
  /** Space with the box empty: TAKE as usual. */
  | { kind: 'take' }
  /** Esc with the box empty: OUT as usual. */
  | { kind: 'out' }
  /** ↑ / ↓: digits cleared, then select. */
  | { kind: 'select'; direction: 'up' | 'down' }
  /** Space with digits pending: nothing is taken (the zone says why). */
  | { kind: 'ignored' }
  /** Esc with digits pending: the digits are cleared, nothing goes off air. */
  | { kind: 'cleared' };

export interface Step {
  state: EntryState;
  effect: Effect;
}

export const MAX_DIGITS = 4;

export function initial(): EntryState {
  return { status: 'empty', digits: '', cued: null };
}

/** Digits are pending (typing, Space pressed, or an unknown number on screen). */
export function hasDigits(s: EntryState): boolean {
  return s.status === 'typing' || s.status === 'spaceIgnored' || s.status === 'unknown';
}

export function numberOf(digits: string): number {
  return digits.length ? Number(digits) : 0;
}

function evaluate(digits: string, lookup: Lookup): EntryState {
  if (!digits.length) return initial();
  const match = lookup(numberOf(digits));
  return { status: match ? 'typing' : 'unknown', digits, cued: null };
}

const none: Effect = { kind: 'none' };

/** 0–9 (top row or numpad): starts a number or adds a digit (max 4). */
export function digit(s: EntryState, d: number, lookup: Lookup): Step {
  const pending = hasDigits(s) ? s.digits : '';
  if (pending.length >= MAX_DIGITS) return { state: s, effect: none };
  return { state: evaluate(pending + String(d), lookup), effect: none };
}

/** Backspace removes a digit; with the box empty it does nothing. */
export function backspace(s: EntryState, lookup: Lookup): Step {
  if (!hasDigits(s)) return { state: initial(), effect: none };
  return { state: evaluate(s.digits.slice(0, -1), lookup), effect: none };
}

/** Enter cues the matching item; an unknown number or an empty box does nothing. */
export function enter(s: EntryState, lookup: Lookup): Step {
  if (s.status !== 'typing' && s.status !== 'spaceIgnored') {
    return { state: s.status === 'unknown' ? s : initial(), effect: none };
  }
  const n = numberOf(s.digits);
  const match = lookup(n);
  if (!match) return { state: { status: 'unknown', digits: s.digits, cued: null }, effect: none };
  return {
    state: { status: 'cued', digits: '', cued: n },
    effect: { kind: 'cue', takeId: n, itemId: match.itemId },
  };
}

/** Space: TAKE with the box empty; with digits pending it does nothing and the zone says so. */
export function space(s: EntryState): Step {
  if (s.status === 'typing' || s.status === 'spaceIgnored') {
    return { state: { ...s, status: 'spaceIgnored' }, effect: { kind: 'ignored' } };
  }
  if (s.status === 'unknown') return { state: s, effect: { kind: 'ignored' } };
  return { state: initial(), effect: { kind: 'take' } };
}

/** Esc: clears pending digits (a second Esc is OUT); with the box empty it is OUT. */
export function escape(s: EntryState): Step {
  if (hasDigits(s)) return { state: initial(), effect: { kind: 'cleared' } };
  return { state: initial(), effect: { kind: 'out' } };
}

/** ↑ / ↓: clears the digits, then selects. */
export function arrow(s: EntryState, direction: 'up' | 'down'): Step {
  void s;
  return { state: initial(), effect: { kind: 'select', direction } };
}

/**
 * The engine answered "not found" for a number (a Take ID key pointing nowhere, or an item
 * deleted between Enter and the answer): the zone turns red for that number.
 */
export function unknownNumber(takeId: number): EntryState {
  return { status: 'unknown', digits: String(takeId), cued: null };
}

export type ZoneTone = 'empty' | 'pending' | 'cued' | 'error';

/** What the zone draws: tone, the box's text, and the 3-line message. */
export interface ZoneView {
  tone: ZoneTone;
  box: string;
  status: string;
  name: string;
  hint: string;
  /** The hint line in amber ("Space ignored: Enter first"). */
  hintWarn: boolean;
}

export function view(s: EntryState, lookup: Lookup): ZoneView {
  switch (s.status) {
    case 'typing':
    case 'spaceIgnored':
      return {
        tone: 'pending',
        box: s.digits,
        status: W.TYPED(s.digits),
        name: lookup(numberOf(s.digits))?.name ?? '',
        hint: s.status === 'spaceIgnored' ? W.SPACE_IGNORED : W.TYPING_HINT,
        hintWarn: s.status === 'spaceIgnored',
      };
    case 'cued':
      return {
        tone: 'cued',
        box: W.BOX_EMPTY,
        status: W.CUED(s.cued ?? 0),
        name: s.cued !== null ? (lookup(s.cued)?.name ?? '') : '',
        hint: W.CUED_HINT,
        hintWarn: false,
      };
    case 'unknown':
      return {
        tone: 'error',
        box: s.digits,
        status: W.UNKNOWN(String(numberOf(s.digits))),
        name: W.UNKNOWN_NAME,
        hint: W.UNKNOWN_HINT,
        hintWarn: false,
      };
    default:
      return {
        tone: 'empty',
        box: W.BOX_EMPTY,
        status: W.EMPTY_STATUS,
        name: '',
        hint: W.EMPTY_HINT,
        hintWarn: false,
      };
  }
}

/** A `Lookup` over a list of `{takeId, id, name}` items. */
export function lookupFrom(items: readonly { id: string; takeId: number; name: string }[]): Lookup {
  const index = new Map(items.map((i) => [i.takeId, { takeId: i.takeId, itemId: i.id, name: i.name }]));
  return (takeId) => index.get(takeId) ?? null;
}
