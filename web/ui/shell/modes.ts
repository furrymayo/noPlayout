// The mode switch's entries (UI.md §0.2 `[ EDIT | PLAYOUT ]`). G2 (a): only Playout is
// rendered until M5 ships Edit; M5 adds `'edit'` here and nowhere else. Hidden, never greyed.

export type Mode = 'playout' | 'edit';

export const MODES: readonly Mode[] = ['edit', 'playout'];

export const DEFAULT_MODE: Mode = 'playout';
