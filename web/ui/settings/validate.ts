// Inline validation of a settings draft (UI.md §4 "Validation inline, under the field, in
// words"): the UI's copy of the rules `settings/document.rs` `validate()` enforces, so Apply
// is disabled before the engine says 422. One home per rule; the engine's own 422 `errors[]`
// land on the same JSON pointers. The wizard reuses the channel rules (ADR 0134).

import { DEFAULT_BINDINGS, TAKE_ID_ENTRY_CODES, displayChord, isReserved } from '../lib/hotkeys.ts';
import type { Channel, FieldError, HotkeyAction, Ndi, Settings } from '../lib/types.ts';
import { settings as W } from '../wording/settings.ts';
import { setup as WS } from '../wording/setup.ts';

export const MAX_CHANNELS = 4;
export const MAX_LAYERS = 998;
export const MIN_PORT = 1024;
export const MAX_PORT = 65535;
export const CHANNEL_IDS = ['1', '2', '3', '4'] as const;

/** D-001: the NDI source name follows the channel's name until edited (`sourceName: null`). */
export function effectiveSourceName(ch: Pick<Channel, 'name' | 'ndi'>): string {
  const own = ch.ndi.sourceName?.trim();
  return own ? own : `NOPLAYOUT ${ch.name.trim()}`;
}

/** Separate Fill & Key: the two exact source names (UI.md §1.3). */
export function separateNames(ch: Pick<Channel, 'name' | 'ndi'>): [string, string] {
  const n = effectiveSourceName(ch);
  return [`${n} FILL`, `${n} KEY`];
}

/** Every NDI source name the channel would announce (none when NDI is off). */
export function announcedNames(ch: Channel): string[] {
  if (!ch.ndi.enabled) return [];
  return ch.ndi.mode === 'separate' ? separateNames(ch) : [effectiveSourceName(ch)];
}

/** D-010 / D-045: Fill + Alpha → Unshaped (straight); Separate Fill & Key → Shaped (premultiplied). */
export function fillTypeDefault(mode: Ndi['mode']): NonNullable<Ndi['fillType']> {
  return mode === 'separate' ? 'shaped' : 'unshaped';
}

export function effectiveFillType(ndi: Ndi): NonNullable<Ndi['fillType']> {
  return ndi.fillType ?? fillTypeDefault(ndi.mode);
}

/** The hotkey actions with their labels (`settings/document.rs` `ACTIONS`, same order). */
export const ACTION_LABELS: ReadonlyArray<[HotkeyAction, string]> = [
  ['take', W.ACTION_TAKE],
  ['takeAndAdvance', W.ACTION_TAKE_AND_ADVANCE],
  ['nextStep', W.ACTION_NEXT_STEP],
  ['out', W.ACTION_OUT],
  ['clearAll', W.ACTION_CLEAR_ALL_PLAIN],
  ['selectPrevious', W.ACTION_SELECT_PREVIOUS],
  ['selectNext', W.ACTION_SELECT_NEXT],
  ['sendPending', W.ACTION_SEND_PENDING],
];

export function actionLabel(action: string): string {
  return ACTION_LABELS.find(([a]) => a === action)?.[1] ?? action;
}

const ALTERNATE_LABELS: Record<string, string> = {
  'Ctrl+Space': W.ACTION_TAKE,
  'Ctrl+Shift+Space': W.ACTION_NEXT_STEP,
};

/**
 * Why `chord` cannot be bound to `action`: a Take ID entry key, a fixed alternate, or another
 * action's key ("→ is already NEXT STEP"). `null` when it is free.
 */
export function bindingConflict(
  chord: string,
  action: string,
  bindings: Readonly<Record<string, readonly string[]>>,
): string | null {
  // The engine's rule: digits, numpad digits, NumpadEnter and Backspace under any modifier,
  // and a bare Enter (Ctrl+Enter is the default for Send pending changes).
  const base = chord.split('+').pop() ?? chord;
  if ((TAKE_ID_ENTRY_CODES.has(base) && base !== 'Enter') || chord === 'Enter') return W.RESERVED_KEY;
  const alt = ALTERNATE_LABELS[chord];
  if (alt) return W.CONFLICT(displayChord(chord), alt);
  for (const [other] of ACTION_LABELS) {
    if (other === action) continue;
    if (bindings[other]?.includes(chord)) return W.CONFLICT(displayChord(chord), actionLabel(other));
  }
  return null;
}

/** `isReserved` from the hotkey layer, re-exported for the Take ID keys table. */
export { isReserved };

const field = (path: string, message: string): FieldError => ({ path, message });

/** The channel rules (names, source names), shared by the wizard's Channels and Outputs steps. */
export function validateChannels(channels: Channel[]): FieldError[] {
  const errors: FieldError[] = [];
  const names = new Map<string, number>();
  const ndiNames = new Map<string, number>();
  channels.forEach((c, i) => {
    const p = `/channels/${i}`;
    const name = c.name.trim();
    if (!name) {
      errors.push(field(`${p}/name`, WS.NAME_EMPTY));
    } else {
      const key = name.toLowerCase();
      const first = names.get(key);
      if (first !== undefined) errors.push(field(`${p}/name`, WS.NAME_TAKEN(channels[first]!.name.trim())));
      else names.set(key, i);
    }
    if (c.ndi.sourceName !== null && !c.ndi.sourceName.trim()) {
      errors.push(field(`${p}/ndi/sourceName`, WS.SOURCE_NAME_EMPTY));
    }
    for (const n of announcedNames(c)) {
      const key = n.toLowerCase();
      if (ndiNames.has(key)) {
        if (!errors.some((e) => e.path === `${p}/ndi/sourceName`)) {
          errors.push(field(`${p}/ndi/sourceName`, WS.SOURCE_NAME_TAKEN));
        }
      } else {
        ndiNames.set(key, i);
      }
    }
    if (!Number.isInteger(c.layers) || c.layers < 1 || c.layers > MAX_LAYERS) {
      errors.push(field(`${p}/layers`, W.LAYERS_RANGE));
    }
  });
  if (channels.length < 1 || channels.length > MAX_CHANNELS) {
    errors.push(field('/channels', WS.UP_TO_FOUR));
  }
  return errors;
}

function validPort(port: number): boolean {
  return Number.isInteger(port) && port >= MIN_PORT && port <= MAX_PORT;
}

export const TOKEN_RE = /^[A-Za-z0-9_-]{16,128}$/;

/** Every rule of `validate()` in words, by JSON pointer. */
export function validateSettings(doc: Settings): FieldError[] {
  const errors = validateChannels(doc.channels);
  if (!validPort(doc.server.port)) errors.push(field('/server/port', W.PORT_RANGE));
  if (!validPort(doc.rosstalk.port)) errors.push(field('/rosstalk/port', W.PORT_RANGE));
  if (doc.rosstalk.enabled && doc.rosstalk.port === doc.server.port) {
    errors.push(field('/rosstalk/port', W.ROSSTALK_SAME_PORT));
  }
  const token = doc.server.accessToken;
  if (typeof token === 'string' && !TOKEN_RE.test(token)) {
    errors.push(field('/server/accessToken', W.TOKEN_RULE));
  }
  if (doc.ui.previewMonitors !== null && typeof doc.ui.previewMonitors !== 'boolean') {
    errors.push(field('/ui/previewMonitors', 'Check this setting.'));
  }
  if (!Number.isFinite(doc.ui.uiScale) || doc.ui.uiScale <= 0) {
    errors.push(field('/ui/uiScale', W.UI_SCALE_RULE));
  }
  for (const [action] of ACTION_LABELS) {
    for (const chord of doc.hotkeys.bindings[action] ?? []) {
      const why = bindingConflict(chord, action, doc.hotkeys.bindings);
      if (why) errors.push(field(`/hotkeys/bindings/${action}`, why));
    }
  }
  return errors;
}

/** The engine's defaults for the bindings, as a fresh mutable map (Reset to defaults). */
export function defaultBindings(): Record<string, string[]> {
  return Object.fromEntries(Object.entries(DEFAULT_BINDINGS).map(([a, c]) => [a, [...c]]));
}

/** The first error for a pointer, else `null`; the forms index errors this way. */
export function errorAt(errors: readonly FieldError[], path: string): string | null {
  return errors.find((e) => e.path === path)?.message ?? null;
}

/** Errors under a pointer prefix (a channel card shows every error of `/channels/{i}`). */
export function errorsUnder(errors: readonly FieldError[], prefix: string): FieldError[] {
  return errors.filter((e) => e.path === prefix || e.path.startsWith(`${prefix}/`));
}
