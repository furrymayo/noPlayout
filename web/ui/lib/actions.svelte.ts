// Shell actions other packages provide (ADR 0131): the shell shows a control only once its
// handler is registered (UI.md §0.7: no dead controls). U1 registers `renumber` (the Renumber
// dialog) and `key` (transport keys); U3 may register `openSettingsSection`.

import type { Resolved } from './hotkeys.ts';

export interface ShellActions {
  /** Show menu → "Renumber…" (U1's dialog). */
  renumber?: () => void;
  /** A resolved transport key in Playout (U1's transport + Take ID entry). */
  key?: (resolved: Resolved, event: KeyboardEvent) => void;
  /** Return keyboard focus to the rundown after a field commits (ADR-D `focusRundown()`). */
  focusRundown?: () => void;
  /** Ctrl+Enter outside a field: send the selected item's pending changes (U2's data panel registers; U1's key handler calls it for `sendPending`). */
  sendPending?: () => void;
  /** The data panel's "Find in library" for a missing graphic (U1's picker, opened for that item). */
  openLibraryPicker?: (itemId: string) => void;
  /** The data panel's "Import…" for a missing graphic (U1's import flow). */
  importPackage?: () => void;
}

export const shellActions: ShellActions = $state({});

export function registerShellAction<K extends keyof ShellActions>(name: K, handler: ShellActions[K]): () => void {
  shellActions[name] = handler;
  return () => {
    if (shellActions[name] === handler) delete shellActions[name];
  };
}
