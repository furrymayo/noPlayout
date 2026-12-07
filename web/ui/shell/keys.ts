// What the shell does with a resolved key (ADR 0130/0131): dialog Esc closes the dialog, a
// field's Enter/Esc leaves the field, everything else goes to the registered Playout handler.
// D-054: TAKE, OUT, CLEAR LAYER and CLEAR ALL never open a confirmation; the operator is
// trusted. `keys.test.ts` asserts no key path reaches the dialog queue.

import type { ShellActions } from '../lib/actions.svelte.ts';
import type { Resolved } from '../lib/hotkeys.ts';
import { type DialogEntry, cancelButton, closeTopModal } from '../lib/ui.svelte.ts';
import { FIELD_CANCEL, FIELD_COMMIT, notifyField } from '../lib/field-keys.ts';

export interface KeyDeps {
  actions: ShellActions;
  /** The dialog on screen, if any. */
  topDialog: () => DialogEntry | null;
  closeDialog: (id: number, button: string) => void;
  blurActive: () => void;
}

export function dispatchKey(resolved: Resolved, event: KeyboardEvent, deps: KeyDeps): void {
  switch (resolved.kind) {
    case 'dialogClose': {
      const d = deps.topDialog();
      const c = d ? cancelButton(d) : null;
      if (d && c) deps.closeDialog(d.id, c.id);
      else if (!d) closeTopModal();
      return;
    }
    case 'fieldCommit':
      notifyField(event, FIELD_COMMIT);
      deps.blurActive();
      deps.actions.focusRundown?.();
      return;
    case 'fieldBlur':
      notifyField(event, FIELD_CANCEL);
      deps.blurActive();
      return;
    default:
      deps.actions.key?.(resolved, event);
  }
}
