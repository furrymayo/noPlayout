// Every on-screen string of the channel tabs, the monitors' chrome and the On-air strip
// (UI.md §2.1–§2.3, §2.5, §2.10 (a) = D-032; rev 4 p.4, p.6; m4-wording §2). Recovery texts
// are in `recovery.ts`, the data panel's in `data.ts`. ADR 0131 / ADR-I.

export const strip = {
  // ---- Channel tabs (UI.md §2.2 "Channel tabs") ----------------------------------------------
  TABS_LABEL: 'Channel',
  TABS_NOTE: 'Channel tabs follow the selected item',
  TAB_ON_AIR: 'on air',
  TAB_DEGRADED: 'Settings not fully applied',

  // ---- Monitors (UI.md §2.2) ----------------------------------------------------------------
  PREVIEW_LABEL: 'PREVIEW',
  PROGRAM_LABEL: 'PROGRAM',
  PROGRAM_SUB: 'renderer output',
  NOTHING_CUED: 'Nothing cued',
  NOTHING_ON_AIR: 'Nothing on air',
  /** "Takes to Layer 3" */
  TAKES_TO: (layer: number) => `Takes to Layer ${layer}`,
  /** "Takes to Layer 3 · replaces 11 L3 · #23 Mitchell on air" */
  TAKES_TO_REPLACES: (layer: number, label: string) => `Takes to Layer ${layer} · replaces ${label} on air`,
  PROGRAM_FOOTER: 'Checkerboard = transparent (key)',

  // ---- On-air strip (UI.md §2.2 "On-air strip", rev 4 p.6) ----------------------------------
  ON_AIR: 'On air',
  /** "L1 · 10 Scorebug" (the engine's label: "10 Scorebug" or "API: …"). */
  CHIP: (layer: number, label: string) => `L${layer} · ${label}`,
  /** The [■] on a chip: OUT on that instance (UI.md §2.2). */
  CHIP_OUT: (label: string) => `Take ${label} off air (OUT)`, // WORDING: Usopp to confirm (hover of the ■)
  /** "step 1 of 2" readout on a chip with more than one step. */
  CHIP_STEP: (step: number, count: number) => `${step}/${count}`, // WORDING: Usopp to confirm
  CHIP_LOADING: 'loading…', // WORDING: Usopp to confirm (phase `loading`)
  CHIP_LOAD_FAILED: "didn't load", // WORDING: Usopp to confirm (phase `load-failed`)

  // ---- Pinned actions (UI.md §2.10 (a), D-032) ------------------------------------------------
  /** "Set clock…": an action with a payload. */
  PINNED_WITH_PAYLOAD: (name: string) => `${name}…`,
  /** Form title "Set clock · 10 Scorebug ON AIR" (the ON AIR is a chip). */
  ACTION_FORM_TITLE: (action: string, label: string) => `${action} · ${label}`,
  ACTION_FORM_ON_AIR: 'ON AIR',
  ACTION_FORM_NOTE: 'Empty fields are left unchanged. Goes to air at once. Hotkeys paused while typing.',
  ACTION_FORM_CANCEL: 'Cancel',
  ACTION_FORM_CANCEL_KEY: 'Esc',
  ACTION_FORM_SEND_KEY: 'Enter',
  /** The send button repeats the action's verb: "Set". */
  ACTION_FORM_SEND: (action: string) => action.split(/[\s…]/)[0] || action,
  ACTION_FORM_UNCHANGED: 'unchanged',
} as const;
