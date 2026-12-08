// ADR 0130 (ADR-D): chord table incl. the numpad layout (off by default) and the typing-safe
// alternates; the KeyContext gate (dialog, field, screen); the fixed Take ID entry rows.
import { describe, expect, it } from 'vitest';
import {
  ALTERNATES,
  DEFAULT_BINDINGS,
  type KeyContext,
  type KeyLike,
  NUMPAD_LAYOUT,
  type Resolved,
  chordOf,
  displayChord,
  install,
  isReserved,
  resolve,
} from './hotkeys.ts';

const key = (code: string, mods: Partial<KeyLike> = {}): KeyLike => ({
  code,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ...mods,
});

const playout: KeyContext = { screen: 'playout', dialogOpen: false, fieldFocused: false };
const inField: KeyContext = { ...playout, fieldFocused: true };
const inDialog: KeyContext = { ...playout, dialogOpen: true };
const settings: KeyContext = { ...playout, screen: 'settings' };

const std = { bindings: DEFAULT_BINDINGS, layout: 'standard' as const };
const pad = { bindings: DEFAULT_BINDINGS, layout: 'numpad' as const };

describe('chordOf', () => {
  it('uses canonical Ctrl+Shift+Alt+Meta order and KeyboardEvent.code names', () => {
    expect(chordOf(key('Space'))).toBe('Space');
    expect(chordOf(key('Space', { shiftKey: true, ctrlKey: true }))).toBe('Ctrl+Shift+Space');
    expect(chordOf(key('KeyA', { metaKey: true, altKey: true, shiftKey: true, ctrlKey: true }))).toBe('Ctrl+Shift+Alt+Meta+KeyA');
    expect(chordOf(key('ArrowRight'))).toBe('ArrowRight');
    expect(chordOf(key('ShiftLeft', { shiftKey: true }))).toBeNull();
    expect(chordOf(key(''))).toBeNull();
  });
});

describe('resolve: the chord table in Playout', () => {
  const rows: [string, Partial<KeyLike>, Resolved | null][] = [
    ['Space', {}, { kind: 'action', action: 'take', source: 'binding' }],
    ['Space', { shiftKey: true }, { kind: 'action', action: 'takeAndAdvance', source: 'binding' }],
    ['ArrowRight', {}, { kind: 'action', action: 'nextStep', source: 'binding' }],
    ['Escape', {}, { kind: 'action', action: 'out', source: 'binding' }],
    ['Escape', { shiftKey: true }, { kind: 'action', action: 'clearAll', source: 'binding' }],
    ['ArrowUp', {}, { kind: 'action', action: 'selectPrevious', source: 'binding' }],
    ['ArrowDown', {}, { kind: 'action', action: 'selectNext', source: 'binding' }],
    ['Enter', { ctrlKey: true }, { kind: 'action', action: 'sendPending', source: 'binding' }],
    ['Space', { ctrlKey: true }, { kind: 'action', action: 'take', source: 'alternate' }],
    ['Space', { ctrlKey: true, shiftKey: true }, { kind: 'action', action: 'nextStep', source: 'alternate' }],
    ['Digit1', {}, { kind: 'digit', digit: 1 }],
    ['Numpad7', {}, { kind: 'digit', digit: 7 }],
    ['Enter', {}, { kind: 'enter' }],
    ['NumpadEnter', {}, { kind: 'enter' }],
    ['Backspace', {}, { kind: 'backspace' }],
    ['KeyQ', {}, null],
    ['NumpadAdd', {}, null], // standard layout: the pad's operators do nothing
    ['Digit1', { shiftKey: true }, null], // a modified digit is not Take ID entry
  ];
  it.each(rows)('%s %j', (code, mods, expected) => {
    expect(resolve(chordOf(key(code, mods)), playout, std)).toEqual(expected);
  });

  it('a remapped binding wins over the default', () => {
    const bindings = { ...DEFAULT_BINDINGS, take: ['KeyT'], out: ['KeyO'] };
    expect(resolve('KeyT', playout, { bindings, layout: 'standard' })).toEqual({ kind: 'action', action: 'take', source: 'binding' });
    expect(resolve('Space', playout, { bindings, layout: 'standard' })).toBeNull();
    expect(resolve('Escape', playout, { bindings, layout: 'standard' })).toBeNull();
  });

  it('the show Take ID keys resolve after bindings', () => {
    const takeIdKeys = [{ key: 'F1', takeId: 10, action: 'cue' as const }];
    expect(resolve('F1', playout, { ...std, takeIdKeys })).toEqual({ kind: 'takeIdKey', binding: takeIdKeys[0] });
    expect(resolve('F2', playout, { ...std, takeIdKeys })).toBeNull();
  });
});

describe('resolve: the G1 number pad layout', () => {
  it('is off by default and adds the four operators when on', () => {
    expect(NUMPAD_LAYOUT).toEqual({ NumpadAdd: 'take', NumpadMultiply: 'takeAndAdvance', NumpadDecimal: 'nextStep', NumpadSubtract: 'out' });
    for (const [code, action] of Object.entries(NUMPAD_LAYOUT)) {
      expect(resolve(code, playout, std)).toBeNull();
      expect(resolve(code, playout, pad)).toEqual({ kind: 'action', action, source: 'numpad' });
    }
    // Digits and Enter on the pad are the fixed entry rows under both layouts.
    expect(resolve('Numpad3', playout, pad)).toEqual({ kind: 'digit', digit: 3 });
    expect(resolve('NumpadEnter', playout, pad)).toEqual({ kind: 'enter' });
  });
});

describe('resolve: the KeyContext gate', () => {
  it('in a field only the alternates fire; Enter commits, Esc leaves and never OUTs', () => {
    expect(resolve('Space', inField, std)).toBeNull();
    expect(resolve('Escape', inField, std)).toEqual({ kind: 'fieldBlur' });
    expect(resolve('Enter', inField, std)).toEqual({ kind: 'fieldCommit' });
    expect(resolve('Digit1', inField, std)).toBeNull();
    expect(resolve('Ctrl+Space', inField, std)).toEqual({ kind: 'action', action: 'take', source: 'alternate' });
    expect(resolve('Ctrl+Shift+Space', inField, std)).toEqual({ kind: 'action', action: 'nextStep', source: 'alternate' });
    expect(resolve('Shift+Escape', inField, std)).toBeNull();
    expect(resolve('Ctrl+Enter', inField, std)).toEqual({ kind: 'action', action: 'sendPending', source: 'binding' });
    expect(resolve('Ctrl+Enter', inDialog, std)).toBeNull();
  });

  it('in a dialog only Esc does anything, and it closes the dialog', () => {
    expect(resolve('Escape', inDialog, std)).toEqual({ kind: 'dialogClose' });
    expect(resolve('Space', inDialog, std)).toBeNull();
    expect(resolve('Ctrl+Space', inDialog, std)).toBeNull();
    expect(resolve('Escape', { ...inDialog, fieldFocused: true }, std)).toEqual({ kind: 'fieldBlur' });
  });

  it('outside Playout nothing fires; Edit fires only with "Enable hotkeys in Edit mode"', () => {
    expect(resolve('Space', settings, std)).toBeNull();
    expect(resolve('Ctrl+Space', { ...settings, fieldFocused: true }, std)).toBeNull();
    expect(resolve('Digit1', { ...playout, screen: 'health' }, std)).toBeNull();
    expect(resolve('Space', { ...playout, screen: 'edit' }, std)).toBeNull();
    expect(resolve('Space', { ...playout, screen: 'edit' }, { ...std, inEditMode: true })).toEqual({ kind: 'action', action: 'take', source: 'binding' });
  });
});

describe('reserved chords and display', () => {
  it('Take ID entry keys and the alternates are reserved', () => {
    expect(isReserved('Digit5')).toBe(true);
    expect(isReserved('Numpad0')).toBe(true);
    expect(isReserved('Enter')).toBe(true);
    expect(isReserved('Backspace')).toBe(true);
    expect(isReserved('Ctrl+Space')).toBe(true);
    expect(isReserved('Space')).toBe(false);
    expect(Object.keys(ALTERNATES)).toEqual(['Ctrl+Space', 'Ctrl+Shift+Space']);
  });

  it('displays arrows and short names as Settings shows them', () => {
    expect(displayChord('ArrowRight')).toBe('→');
    expect(displayChord('Shift+Escape')).toBe('Shift+Esc');
    expect(displayChord('Ctrl+Shift+Space')).toBe('Ctrl+Shift+Space');
    expect(displayChord('Ctrl+KeyD')).toBe('Ctrl+D');
    expect(displayChord('Digit7')).toBe('7');
  });
});

describe('install', () => {
  it('listens once, capturing, never fires on auto-repeat and consumes the repeat of a resolved key', () => {
    const listeners: { type: string; fn: EventListener; opts: unknown }[] = [];
    const target = {
      addEventListener: (type: string, fn: EventListener, opts: unknown) => listeners.push({ type, fn, opts }),
      removeEventListener: (type: string) => listeners.splice(listeners.findIndex((l) => l.type === type), 1),
    } as unknown as Window;
    const seen: Resolved[] = [];
    const uninstall = install(target, {
      ...std,
      context: () => playout,
      onKey: (r) => seen.push(r),
    });
    expect(listeners).toHaveLength(1);
    expect(listeners[0]?.opts).toEqual({ capture: true });
    const fire = (code: string, extra: Partial<KeyboardEvent> = {}) => {
      let prevented = false;
      listeners[0]?.fn({ ...key(code), repeat: false, ...extra, preventDefault: () => (prevented = true), stopPropagation: () => {} } as unknown as Event);
      return prevented;
    };
    expect(fire('Space')).toBe(true);
    // A held Space: no second TAKE, but the repeat is consumed so the browser cannot turn it
    // into a native press of the focused button (review t_5862947a R1; real-browser proof in
    // browser-tests/held-keys.mjs).
    expect(fire('Space', { repeat: true })).toBe(true);
    expect(fire('Enter', { repeat: true })).toBe(true);
    // A key the layer does not own keeps its native repeat.
    expect(fire('KeyQ', { repeat: true })).toBe(false);
    expect(fire('KeyQ')).toBe(false);
    expect(seen).toEqual([{ kind: 'action', action: 'take', source: 'binding' }]);
    uninstall();
    expect(listeners).toHaveLength(0);
  });
});
