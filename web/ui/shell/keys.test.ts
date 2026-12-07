// D-054 (common-ui item 5): TAKE, OUT, CLEAR LAYER, CLEAR ALL and every other key path act at
// once; none opens a dialog. Dialog Esc closes the dialog; field Enter/Esc leave the field.
import { beforeEach, describe, expect, it } from 'vitest';
import type { HotkeyAction, Resolved } from '../lib/hotkeys.ts';
import { openDialog, resetUi, ui } from '../lib/ui.svelte.ts';
import { dispatchKey, type KeyDeps } from './keys.ts';

const event = {} as KeyboardEvent;

function deps(): KeyDeps & { seen: Resolved[]; blurred: number; closed: string[]; focused: number } {
  const d = {
    seen: [] as Resolved[],
    blurred: 0,
    closed: [] as string[],
    focused: 0,
    actions: {} as KeyDeps['actions'],
    topDialog: () => ui.dialogs[0] ?? null,
    closeDialog: (_id: number, button: string) => {
      d.closed.push(button);
      ui.dialogs.splice(0);
    },
    blurActive: () => {
      d.blurred += 1;
    },
  };
  d.actions = {
    key: (r) => d.seen.push(r),
    focusRundown: () => {
      d.focused += 1;
    },
  };
  return d;
}

beforeEach(() => resetUi());

describe('dispatchKey', () => {
  it.each(['take', 'takeAndAdvance', 'nextStep', 'out', 'clearAll', 'selectPrevious', 'selectNext', 'sendPending'] as HotkeyAction[])(
    '%s goes straight to the Playout handler and opens no dialog',
    (action) => {
      const d = deps();
      dispatchKey({ kind: 'action', action, source: 'binding' }, event, d);
      expect(d.seen).toEqual([{ kind: 'action', action, source: 'binding' }]);
      expect(ui.dialogs).toHaveLength(0);
    },
  );

  it('Take ID entry keys and Take ID keys open no dialog either', () => {
    const d = deps();
    const keys: Resolved[] = [
      { kind: 'digit', digit: 4 },
      { kind: 'enter' },
      { kind: 'backspace' },
      { kind: 'takeIdKey', binding: { key: 'F1', takeId: 10, action: 'cueAndTake' } },
    ];
    for (const k of keys) dispatchKey(k, event, d);
    expect(d.seen).toEqual(keys);
    expect(ui.dialogs).toHaveLength(0);
  });

  it('with no handler registered nothing happens and still no dialog', () => {
    const d = deps();
    d.actions = {};
    dispatchKey({ kind: 'action', action: 'clearAll', source: 'binding' }, event, d);
    expect(ui.dialogs).toHaveLength(0);
  });

  it('dialog Esc presses the cancel button of the top dialog', () => {
    const d = deps();
    void openDialog({ title: 'x', buttons: [{ id: 'cancel', label: 'Cancel' }, { id: 'go', label: 'Go', isDefault: true }], cancelId: 'cancel' });
    dispatchKey({ kind: 'dialogClose' }, event, d);
    expect(d.closed).toEqual(['cancel']);
    expect(ui.dialogs).toHaveLength(0);
  });

  it('field Enter blurs and returns focus to the rundown; field Esc only blurs', () => {
    const d = deps();
    dispatchKey({ kind: 'fieldCommit' }, event, d);
    expect(d.blurred).toBe(1);
    expect(d.focused).toBe(1);
    dispatchKey({ kind: 'fieldBlur' }, event, d);
    expect(d.blurred).toBe(2);
    expect(d.focused).toBe(1);
    expect(d.seen).toEqual([]);
  });
});
