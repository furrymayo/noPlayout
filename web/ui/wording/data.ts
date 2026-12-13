// Every on-screen string of the data panel and the schema form (UI.md §2.2 "Data panel",
// §2.5, §0.6; rev 3 p.8/p.11; m4-wording Q1, Q2 and §2 "Data panel"). ADR 0131 / ADR-I.

export const data = {
  LABEL: 'Data',
  /** Title chip and sub-line states (rev 4 p.6; UI.md §2.2 "Matchup (cued)" / "… ON AIR: changes go live"). */
  CUED_CHIP: 'CUED',
  CUED_SUB: 'Not on air yet',
  ON_AIR_CHIP: 'ON AIR',
  ON_AIR_SUB: 'changes go live',
  FROZEN_CHIP: '❄ Updates frozen',
  LIVE_UPDATES: 'Live updates',
  NOTHING_SELECTED: 'Select an item to edit its data.', // WORDING: Usopp to confirm
  MENU_LABEL: 'More',
  MENU_RESET: "Reset to the graphic's defaults",

  // ---- Pending changes (UI.md §2.5 "Updates frozen, changes pending") -------------------------
  /** "2 changes not sent" */
  PENDING: (n: number) => `${n} ${n === 1 ? 'change' : 'changes'} not sent`,
  UPDATE: 'Update',
  UPDATE_KEY: 'Ctrl+Enter',
  DISCARD: 'Discard',

  // ---- Custom actions (UI.md §2.2; m4-wording Q2) --------------------------------------------
  ACTIONS: 'Actions',
  /** "Actions work once Matchup is on air." */
  ACTIONS_WAIT: (name: string) => `Actions work once ${name} is on air.`,
  PIN: 'Show on the On-air strip',
  ACTION_SEND: (action: string) => action.split(/[\s…]/)[0] || action,
  ACTION_CANCEL: 'Cancel',
  ACTION_NOTE: 'Empty fields are left unchanged. Goes to air at once. Hotkeys paused while typing.',

  // ---- Reset to the graphic's defaults (m4-wording Q1) ------------------------------------
  /** "Matchup reset to the graphic's defaults · Ctrl+Z undoes" */
  RESET_TOAST: (name: string) => `${name} reset to the graphic's defaults · Ctrl+Z undoes`,
  RESET_TOAST_FROZEN: (name: string) => `${name} reset to the graphic's defaults`,
  /** "Matchup reset to the graphic's defaults · linked fields unchanged · Ctrl+Z undoes" */
  RESET_TOAST_LINKED: (name: string) => `${name} reset to the graphic's defaults · linked fields unchanged · Ctrl+Z undoes`,
  /** "Matchup reset to the graphic's defaults · linked fields unchanged" */
  RESET_TOAST_FROZEN_LINKED: (name: string) => `${name} reset to the graphic's defaults · linked fields unchanged`,
  RESET_TITLE: (name: string) => `Reset ${name} to the graphic's defaults?`,
  RESET_BODY: (name: string, channel: string) =>
    `${name} is on air on ${channel}. The default values go to air at once, and this can't be undone.`,
  /** "Matchup is on air on Main. Its typed fields go to air with their default values at once, and this can't be undone. Linked fields keep their show variables." */
  RESET_BODY_LINKED: (name: string, channel: string) =>
    `${name} is on air on ${channel}. Its typed fields go to air with their default values at once, and this can't be undone. Linked fields keep their show variables.`,
  /** "All fields are linked to show variables. Nothing to reset." */
  RESET_ALL_LINKED: 'All fields are linked to show variables. Nothing to reset.',
  RESET_CANCEL: 'Cancel',
  RESET_CONFIRM: 'Reset and send to air',
  RESET_FAILED: (name: string) => `Couldn't reset ${name} to the graphic's defaults`,

  // ---- Missing graphic (UI.md §2.5; rev 3 p.11) -------------------------------------------
  MISSING: 'This graphic is no longer in the library.',
  MISSING_NOTE: 'The item and its data are kept. Re-import the package or point the item at another graphic.',
  MISSING_FIND: 'Find in library',
  MISSING_IMPORT: 'Import…',

  // ---- Schema form (ADR 0140; m4-wording §2 "Data panel") -----------------------------------
  WHOLE_NUMBER: 'Use a whole number',
  NUMBER: 'Use a number', // WORDING: Usopp to confirm (not a number at all)
  RANGE: (min: number, max: number) => `Use a number from ${min} to ${max}`,
  MIN: (min: number) => `Use ${min} or more`,
  MAX: (max: number) => `Use ${max} or less`,
  ENUM: 'Choose one of the options',
  REQUIRED: 'Enter a value',
  MAX_LENGTH: (n: number) => `Use at most ${n} characters`,
  PATTERN: "This doesn't match the format the graphic expects",
  ADD_ROW: '+ Add row',
  REMOVE_ROW: 'Remove row',
  MOVE_UP: 'Move up', // WORDING: Usopp to confirm
  MOVE_DOWN: 'Move down', // WORDING: Usopp to confirm
  UNSUPPORTED: "noPlayout can't edit this kind of field. The graphic uses its default.",
  /** Hint under a file/image path: the package's assets folder. */
  PATH_HINT: 'A file in the graphic\'s package, e.g. assets/logo.svg', // WORDING: Usopp to confirm
  COLOR_HEX: 'Hex', // WORDING: Usopp to confirm (label of the colour's text field)
  HOTKEYS_PAUSED: 'Hotkeys paused while typing',
} as const;
