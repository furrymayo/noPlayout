// The keyboard layer (ADR 0130 / ADR-D): one capturing `keydown` listener resolves a chord
// (`KeyboardEvent.code` + modifiers in ADR 0115's canonical order Ctrl+Shift+Alt+Meta) against
// the settings bindings, the fixed Take ID entry rows, the typing-safe alternates and, when
// `layout === 'numpad'`, the G1 number-pad table. `KeyContext` gates everything: transport
// keys fire only in Playout with no dialog and no focused field. Take ID entry itself is a
// state machine in `playout/transport/takeid-entry.ts` (U1); this module only names the keys.

import type { HotkeyAction, KeyLayout, TakeIdKey } from './types.ts';

export type { HotkeyAction } from './types.ts';

export type Screen = 'playout' | 'setup' | 'settings' | 'health' | 'datasources' | 'edit';

export interface KeyContext {
  screen: Screen;
  dialogOpen: boolean;
  fieldFocused: boolean;
}

/** What `chordOf` reads from a `KeyboardEvent`. */
export interface KeyLike {
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  repeat?: boolean;
}

/** ADR 0115: canonical modifier order. */
export const MODIFIER_ORDER = ['Ctrl', 'Shift', 'Alt', 'Meta'] as const;

const MODIFIER_CODES = new Set([
  'ControlLeft',
  'ControlRight',
  'ShiftLeft',
  'ShiftRight',
  'AltLeft',
  'AltRight',
  'MetaLeft',
  'MetaRight',
  'OSLeft',
  'OSRight',
]);

/** `Ctrl+Shift+Space`; `null` for a bare modifier press. */
export function chordOf(e: KeyLike): string | null {
  if (!e.code || MODIFIER_CODES.has(e.code)) return null;
  const parts: string[] = [];
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.shiftKey) parts.push('Shift');
  if (e.altKey) parts.push('Alt');
  if (e.metaKey) parts.push('Meta');
  parts.push(e.code);
  return parts.join('+');
}

/** The defaults of `settings/document.rs` `ACTIONS` (UI.md §0.6). */
export const DEFAULT_BINDINGS: Readonly<Record<HotkeyAction, readonly string[]>> = {
  take: ['Space'],
  takeAndAdvance: ['Shift+Space'],
  nextStep: ['ArrowRight'],
  out: ['Escape'],
  clearAll: ['Shift+Escape'],
  selectPrevious: ['ArrowUp'],
  selectNext: ['ArrowDown'],
  sendPending: ['Ctrl+Enter'],
};

/** D-007: live even inside a text field. Fixed, not editable (ADR 0115). */
export const ALTERNATES: Readonly<Record<string, HotkeyAction>> = {
  'Ctrl+Space': 'take',
  'Ctrl+Shift+Space': 'nextStep',
};

/**
 * G1 (a): the XPression-style number pad, built as drawn (UI.md §0.6), off by default
 * (`hotkeys.layout === 'standard'`). One constant; swap here if Caleb picks otherwise.
 */
export const NUMPAD_LAYOUT: Readonly<Record<string, HotkeyAction>> = {
  NumpadAdd: 'take',
  NumpadMultiply: 'takeAndAdvance',
  NumpadDecimal: 'nextStep',
  NumpadSubtract: 'out',
};

/** The fixed Take ID entry rows (0–9 and numpad digits, Enter, Backspace), never remappable. */
export const TAKE_ID_ENTRY_CODES: ReadonlySet<string> = new Set([
  ...Array.from({ length: 10 }, (_, d) => `Digit${d}`),
  ...Array.from({ length: 10 }, (_, d) => `Numpad${d}`),
  'Enter',
  'NumpadEnter',
  'Backspace',
]);

export type Resolved =
  | { kind: 'action'; action: HotkeyAction; source: 'binding' | 'alternate' | 'numpad' }
  | { kind: 'digit'; digit: number }
  | { kind: 'enter' }
  | { kind: 'backspace' }
  | { kind: 'takeIdKey'; binding: TakeIdKey }
  | { kind: 'fieldCommit' }
  | { kind: 'fieldBlur' }
  | { kind: 'dialogClose' };

export interface ResolveOptions {
  bindings: Readonly<Record<string, readonly string[]>>;
  layout: KeyLayout;
  /** The show's Take ID keys (document `takeIdKeys[]`). */
  takeIdKeys?: readonly TakeIdKey[];
  /** Settings → Hotkeys → Advanced "Enable hotkeys in Edit mode" (M5). */
  inEditMode?: boolean;
}

function digitOf(code: string): number | null {
  const m = code.match(/^(?:Digit|Numpad)(\d)$/);
  return m ? Number(m[1]) : null;
}

/** One chord in one context → what happens, or `null` (the key types or does nothing). */
export function resolve(chord: string | null, ctx: KeyContext, opts: ResolveOptions): Resolved | null {
  if (!chord) return null;
  if (ctx.dialogOpen) {
    if (chord === 'Escape') return { kind: ctx.fieldFocused ? 'fieldBlur' : 'dialogClose' };
    return null;
  }
  const transportScreen = ctx.screen === 'playout' || (ctx.screen === 'edit' && opts.inEditMode === true);
  if (ctx.fieldFocused) {
    // Common-ui item 15: pending changes may be sent while typing in Playout.
    if (ctx.screen === 'playout' && opts.bindings.sendPending?.includes(chord))
      return { kind: 'action', action: 'sendPending', source: 'binding' };
    if (chord === 'Enter' || chord === 'NumpadEnter') return { kind: 'fieldCommit' };
    if (chord === 'Escape') return { kind: 'fieldBlur' };
    const alt = ALTERNATES[chord];
    if (alt && transportScreen) return { kind: 'action', action: alt, source: 'alternate' };
    return null;
  }
  if (!transportScreen) return null;
  const digit = digitOf(chord);
  if (digit !== null) return { kind: 'digit', digit };
  if (chord === 'Enter' || chord === 'NumpadEnter') return { kind: 'enter' };
  if (chord === 'Backspace') return { kind: 'backspace' };
  for (const [action, chords] of Object.entries(opts.bindings)) {
    if (chords.includes(chord)) return { kind: 'action', action: action as HotkeyAction, source: 'binding' };
  }
  const alt = ALTERNATES[chord];
  if (alt) return { kind: 'action', action: alt, source: 'alternate' };
  if (opts.layout === 'numpad') {
    const pad = NUMPAD_LAYOUT[chord];
    if (pad) return { kind: 'action', action: pad, source: 'numpad' };
  }
  const key = opts.takeIdKeys?.find((k) => k.key === chord);
  if (key) return { kind: 'takeIdKey', binding: key };
  return null;
}

/** A chord's conflict with the fixed rows (Settings → Hotkeys refuses these). */
export function isReserved(chord: string): boolean {
  return TAKE_ID_ENTRY_CODES.has(chord) || chord in ALTERNATES;
}

export interface InstallOptions extends ResolveOptions {
  context: () => KeyContext;
  onKey: (resolved: Resolved, event: KeyboardEvent) => void;
  /** Kit diagnostics (`lib/ui-trace.ts`): one line per key the window receives. */
  trace?: (line: string) => void;
}

function describe(r: Resolved | null): string {
  if (!r) return 'no transport key';
  if (r.kind === 'action') return `action ${r.action}`;
  if (r.kind === 'digit') return `digit ${r.digit}`;
  if (r.kind === 'takeIdKey') return `Take ID key ${r.binding.takeId}`;
  return r.kind;
}

/** Text-entry controls and S1 variable inputs pause Playout hotkeys (D3 / S1 D8). */
export function isFieldElement(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  if (tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (tag === 'INPUT' && el.closest('[data-variable-editor]')) return true;
  if (tag === 'INPUT') return !new Set(['checkbox', 'radio', 'range', 'button', 'submit', 'reset', 'file', 'color', 'image', 'hidden']).has((el as HTMLInputElement).type);
  return (el as HTMLElement).isContentEditable === true;
}

/** Inline forms are not modals. Only a target inside the form owns local keys;
 * typing-safe transport alternates still go through the shell context gate.
 */
export function inlineDialogKey(event: KeyboardEvent, context: KeyContext): boolean {
  const el = event.target;
  const dialog = typeof Element !== 'undefined' && el instanceof Element
    ? el.closest<HTMLElement>('[data-inline-dialog]')
    : null;
  if (!dialog || context.dialogOpen || chordOf(event)! in ALTERNATES) return false;
  if (event.code === 'Escape' && isFieldElement(dialog.ownerDocument.activeElement)) {
    event.preventDefault();
    event.stopPropagation();
    (dialog.ownerDocument.activeElement as HTMLElement | null)?.blur();
    dialog.focus();
  } else if (event.code === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    dialog.dispatchEvent(new Event('noplayout:inline-cancel'));
  }
  return true;
}

/** A key a form inside an inline dialog owns (`inlineDialogKey`), without acting on it. */
function inlineDialogOwns(event: KeyboardEvent, context: KeyContext): boolean {
  const el = event.target;
  return typeof Element !== 'undefined' && el instanceof Element
    && el.closest('[data-inline-dialog]') !== null
    && !context.dialogOpen && !(chordOf(event)! in ALTERNATES);
}

/**
 * Install the one capturing `keydown` listener on `target`. Resolved keys are
 * `preventDefault`ed. Auto-repeat never fires a transport action, and a repeat of a key this
 * layer owns is consumed too (ADR 0130 "Held keys"): otherwise the browser turns the held
 * Space or Enter into a native press of whatever button has focus (a second TAKE, or CLEAR
 * ALL). Keys the layer does not own (typing, held Backspace in a field, a dialog's own keys)
 * keep their native repeat. Returns the uninstaller.
 */
export function install(target: Window | Document, opts: InstallOptions): () => void {
  const listener = (ev: Event) => {
    const e = ev as KeyboardEvent;
    if (e.defaultPrevented) return;
    const context = opts.context();
    if (e.repeat) {
      if (inlineDialogOwns(e, context) || !resolve(chordOf(e), context, opts)) return;
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (inlineDialogKey(e, context)) {
      opts.trace?.(`key ${e.code}: inline dialog key`);
      return;
    }
    const resolved = resolve(chordOf(e), context, opts);
    if (opts.trace && chordOf(e)) {
      const target = (e.target as Element | null)?.tagName ?? 'none';
      const where = [`screen ${context.screen}`, `target ${target}`];
      if (context.fieldFocused) where.push('field focused');
      if (context.dialogOpen) where.push('dialog open');
      opts.trace(`key ${chordOf(e)}: ${describe(resolved)} (${where.join(', ')})`);
    }
    if (!resolved) return;
    e.preventDefault();
    e.stopPropagation();
    opts.onKey(resolved, e);
  };
  target.addEventListener('keydown', listener, { capture: true });
  return () => target.removeEventListener('keydown', listener, { capture: true });
}

/** "Ctrl+Shift+Space" → "Ctrl+Shift+Space"; arrows and a few codes as Settings shows them. */
export function displayChord(chord: string): string {
  return chord
    .replace(/ArrowRight$/, '→')
    .replace(/ArrowLeft$/, '←')
    .replace(/ArrowUp$/, '↑')
    .replace(/ArrowDown$/, '↓')
    .replace(/Escape$/, 'Esc')
    .replace(/Backspace$/, '⌫')
    .replace(/^(.*)Digit(\d)$/, '$1$2')
    .replace(/^(.*)Key([A-Z])$/, '$1$2');
}
