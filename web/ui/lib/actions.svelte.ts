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
}

export const shellActions: ShellActions = $state({});

export function registerShellAction<K extends keyof ShellActions>(name: K, handler: ShellActions[K]): () => void {
  shellActions[name] = handler;
  return () => {
    if (shellActions[name] === handler) delete shellActions[name];
  };
}
