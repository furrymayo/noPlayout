import { describe, expect, it } from 'vitest';
import {
  type EntryState,
  type Step,
  arrow,
  backspace,
  digit,
  enter,
  escape,
  hasDigits,
  initial,
  lookupFrom,
  space,
  unknownNumber,
  view,
} from './takeid-entry.ts';

const items = [
  { id: 'a', takeId: 1, name: 'Sponsor bug' },
  { id: 'a2', takeId: 2, name: 'Matchup' },
  { id: 'a212', takeId: 212, name: 'Deep cut' },
  { id: 'b', takeId: 12, name: 'L3 · #11 Carter' },
  { id: 'c', takeId: 21, name: 'Shooting splits' },
  { id: 'd', takeId: 4, name: 'Four' },
  { id: 'e', takeId: 1234, name: 'Long' },
];
const lookup = lookupFrom(items);

/** Type a string of digits from the empty box. */
function typed(digits: string, from: EntryState = initial()): EntryState {
  let s = from;
  for (const ch of digits) s = digit(s, Number(ch), lookup).state;
  return s;
}

describe('UI.md §2.7 key table', () => {
  // | Key | Box empty | Box holds digits |
  const rows: [string, (s: EntryState) => Step, Partial<EntryState>, string, Partial<EntryState>, string][] = [
    // key, press, empty → state, effect, digits("21") → state, effect
    ['0–9', (s) => digit(s, 2, lookup), { status: 'typing', digits: '2' }, 'none', { status: 'typing', digits: '212' }, 'none'],
    ['Backspace', (s) => backspace(s, lookup), { status: 'empty' }, 'none', { status: 'typing', digits: '2' }, 'none'],
    ['Enter', (s) => enter(s, lookup), { status: 'empty' }, 'none', { status: 'cued', digits: '', cued: 21 }, 'cue'],
    ['Space', space, { status: 'empty' }, 'take', { status: 'spaceIgnored', digits: '21' }, 'ignored'],
    ['Esc', escape, { status: 'empty' }, 'out', { status: 'empty', digits: '' }, 'cleared'],
    ['↑', (s) => arrow(s, 'up'), { status: 'empty' }, 'select', { status: 'empty', digits: '' }, 'select'],
    ['↓', (s) => arrow(s, 'down'), { status: 'empty' }, 'select', { status: 'empty', digits: '' }, 'select'],
  ];
  it.each(rows)('%s', (_key, press, emptyState, emptyEffect, pendingState, pendingEffect) => {
    const fromEmpty = press(initial());
    expect(fromEmpty.state).toMatchObject(emptyState);
    expect(fromEmpty.effect.kind).toBe(emptyEffect);
    const fromPending = press(typed('21'));
    expect(fromPending.state).toMatchObject(pendingState);
    expect(fromPending.effect.kind).toBe(pendingEffect);
  });

  it('Enter carries the matched item', () => {
    expect(enter(typed('12'), lookup).effect).toEqual({ kind: 'cue', takeId: 12, itemId: 'b' });
  });

  it('a second Esc after clearing is OUT', () => {
    const first = escape(typed('21'));
    expect(first.effect.kind).toBe('cleared');
    expect(escape(first.state).effect.kind).toBe('out');
  });

  it('Space while typing keeps the digits and sends nothing; Enter then still cues', () => {
    const s = space(typed('21')).state;
    expect(s.digits).toBe('21');
    expect(hasDigits(s)).toBe(true);
    expect(enter(s, lookup).effect.kind).toBe('cue');
  });
});

describe('limits', () => {
  it('caps at 4 digits', () => {
    const s = typed('12345');
    expect(s.digits).toBe('1234');
    expect(s.status).toBe('typing');
  });

  it('numpad and top-row digits are the same key (the caller passes a number)', () => {
    expect(digit(initial(), 9, lookup).state.digits).toBe('9');
  });

  it('no timeout: the state is a value, nothing expires', () => {
    const s = typed('21');
    expect(view(s, lookup).tone).toBe('pending');
  });
});

describe('unknown number (red zone)', () => {
  it('turns red as soon as the digits match nothing', () => {
    const s = typed('47');
    expect(s.status).toBe('unknown');
    expect(view(s, lookup)).toMatchObject({
      tone: 'error',
      box: '47',
      status: 'No item 47',
      name: 'Nothing was cued',
      hint: 'Esc clears',
    });
  });

  it('Enter does nothing on an unknown number: the cue stays', () => {
    const r = enter(typed('47'), lookup);
    expect(r.effect.kind).toBe('none');
    expect(r.state.status).toBe('unknown');
  });

  it('clears on the next digit (4 → 47 is red, then 4 again after Backspace is amber)', () => {
    expect(typed('4').status).toBe('typing');
    const red = typed('47');
    expect(red.status).toBe('unknown');
    expect(backspace(red, lookup).state).toMatchObject({ status: 'typing', digits: '4' });
    expect(digit(typed('4'), 7, lookup).state.status).toBe('unknown');
  });

  it('clears on Esc without OUT', () => {
    const r = escape(typed('47'));
    expect(r.state.status).toBe('empty');
    expect(r.effect.kind).toBe('cleared');
  });

  it('Space on an unknown number takes nothing', () => {
    expect(space(typed('47')).effect.kind).toBe('ignored');
  });

  it('a Take ID key pointing nowhere shows the same red zone', () => {
    expect(view(unknownNumber(47), lookup).status).toBe('No item 47');
  });

  it('"0" matches nothing (Take IDs start at 1)', () => {
    expect(typed('0').status).toBe('unknown');
  });
});

describe('zone views (tokens table)', () => {
  it('empty', () => {
    expect(view(initial(), lookup)).toEqual({
      tone: 'empty',
      box: '#',
      status: 'Type a number',
      name: '',
      hint: 'Enter cues it on Preview',
      hintWarn: false,
    });
  });

  it('typing names the match', () => {
    expect(view(typed('21'), lookup)).toEqual({
      tone: 'pending',
      box: '21',
      status: 'Typed 21 · not cued',
      name: 'Shooting splits',
      hint: 'Enter cues · Esc clears',
      hintWarn: false,
    });
  });

  it('space pressed while typing', () => {
    expect(view(space(typed('21')).state, lookup)).toMatchObject({
      tone: 'pending',
      hint: 'Space ignored: Enter first',
      hintWarn: true,
    });
  });

  it('just cued: box clears, ✓ line stays until the next key', () => {
    const cued = enter(typed('21'), lookup).state;
    expect(view(cued, lookup)).toEqual({
      tone: 'cued',
      box: '#',
      status: '✓ 21 cued',
      name: 'Shooting splits',
      hint: 'Space takes it',
      hintWarn: false,
    });
    expect(digit(cued, 1, lookup).state).toMatchObject({ status: 'typing', digits: '1' });
    expect(space(cued).effect.kind).toBe('take');
    expect(escape(cued).effect.kind).toBe('out');
  });
});
