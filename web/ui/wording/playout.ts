// Every on-screen string of the Playout screen U1 builds (ADR 0131 / ADR-I): rundown, menus,
// dialogs, library picker and import, transport keys and target readout, restore prompt.
// UI.md rev 4 words verbatim where they exist (§2.1–§2.7, tokens); Usopp's M4 wording pass
// (design/m4-wording.md, final) for the rest; `// WORDING: Usopp to confirm` where neither has
// the text. Button sub-lines are lower-case fragments (m4-wording). `wording.test.ts`
// snapshots this list for Usopp's card.

export const playout = {
  // ---- rundown panel (UI.md §2.1, §2.2) ----
  RUNDOWN: 'RUNDOWN',
  ADD: '+ Add',
  COL_ID: 'ID',
  COL_ITEM: 'ITEM',
  TAG_ON_AIR: 'ON AIR',
  TAG_PVW: 'PVW',
  /** "2 steps" (idle), "0/2" (on air or cued) */
  STEPS: (n: number) => `${n} steps`,
  STEP_OF: (step: number, count: number) => `${step}/${count}`,
  /** The "!" of a row whose graphic is missing from the library (UI.md §2.5). */
  MISSING_MARK: '!',
  MISSING_HOVER: 'This graphic is no longer in the library.',
  /** Collapsed group: "2ND HALF · 6 items" */
  GROUP_COUNT: (n: number) => `${n} ${n === 1 ? 'item' : 'items'}`,
  ROW_MENU: 'More',

  // Empty show (UI.md §2.5; "Build one in Edit" hidden until M5, G2 a)
  EMPTY_TITLE: 'No graphics in this show yet.',
  EMPTY_IMPORT: 'Import OGraf package',
  EMPTY_ADD: 'Add from library',

  // Item ⋯ menu (m4-wording §2 Rundown: Rename · Take ID… · Target… · Duplicate (Ctrl+D) · ─ · Delete)
  MENU_RENAME: 'Rename',
  MENU_TAKE_ID: 'Take ID…',
  MENU_TARGET: 'Target…',
  MENU_DUPLICATE: 'Duplicate',
  MENU_DUPLICATE_KEY: 'Ctrl+D',
  MENU_DELETE: 'Delete',

  // Group ⋯ menu
  MENU_RENAME_GROUP: 'Rename group',
  MENU_DELETE_GROUP: 'Delete group',
  MENU_RENUMBER: 'Renumber…',
  GROUP_DELETED: (name: string, n: number) =>
    `Deleted group ${name} · its ${n} ${n === 1 ? 'item stays' : 'items stay'} in the rundown · Ctrl+Z undoes`,
  RENAME_GROUP_TITLE: 'Rename group', // WORDING: Usopp to confirm
  RENAME_GROUP_LABEL: 'Name', // WORDING: Usopp to confirm
  RENAME_BUTTON: 'Rename', // WORDING: Usopp to confirm

  // Delete (m4-wording Q3)
  DELETED: (label: string) => `Deleted ${label} · Ctrl+Z undoes`,
  DELETE_TITLE: (label: string) => `Delete ${label}?`,
  DELETE_ON_AIR_BODY: (name: string, where: string, takeId: number) =>
    `${name} is on air on ${where} and stays on air. Take it off later with ■ on its On-air strip chip. Take ID ${takeId} (and any Stream Deck button that calls it) stops working.`,
  DELETE_KEEP_ON_AIR: 'Delete, keep on air',

  // Take ID edit (UI.md §2.7; tokens "Duplicate number")
  TAKE_ID_EDIT_LABEL: 'Take ID',
  /** The 409's `title` is shown verbatim ("10 is already Scorebug."); these are its option buttons. */
  USE_NEXT_FREE: (n: number) => `Use ${n} (next free)`,
  SWAP_WITH: (holder: string) => `Swap with ${holder}`,
  TAKE_ID_RANGE: 'Whole numbers from 1 to 9999.', // WORDING: Usopp to confirm (a non-number typed into the ID field)

  // Target dialog (m4-wording §2)
  TARGET_TITLE: (label: string) => `Target · ${label}`,
  TARGET_CHANNEL: 'Channel',
  TARGET_LAYER: 'Layer',
  TARGET_LAYERS_HELP: (channel: string, n: number) => `${channel} has layers 1 to ${n}.`,
  TARGET_SAVE: 'Save',

  // Renumber dialog (UI.md §2.7; m4-wording §2)
  RENUMBER_TITLE_GROUP: (group: string) => `Renumber Take IDs · ${group}`,
  RENUMBER_TITLE_SHOW: 'Renumber Take IDs · whole show',
  RENUMBER_START: 'Start at',
  RENUMBER_STEP: 'Step',
  RENUMBER_CONTINUOUS: 'One run through the show',
  RENUMBER_TENS: 'Each group starts at the next ten',
  RENUMBER_HUNDREDS: 'Each group starts at the next hundred',
  /** The engine's `message` (GAP-E4) replaces this once it answers; until then nothing is shown. */
  RENUMBER_PREVIEW: (from: number, to: number) => `New Take IDs: ${from}–${to}`,
  RENUMBER_WARNING: 'Stream Deck buttons that call these numbers will call the new items.',
  RENUMBER_BUTTON: (n: number) => `Renumber ${n} ${n === 1 ? 'item' : 'items'}`,

  // Library picker and import (m4-wording §2)
  PICKER_TITLE: 'Add from library', // WORDING: Usopp to confirm
  PICKER_SEARCH: 'Search graphics',
  PICKER_NO_MATCH: (text: string) => `No graphics match "${text}"`,
  PICKER_EMPTY: 'No graphics in the library yet.',
  PICKER_IMPORT: 'Import OGraf package',
  PICKER_ADD: 'Add to rundown',
  ADD_FAILED: (name: string) => `Couldn't add ${name} to the rundown`,
  IMPORTED: (name: string) => `Imported ${name}`,
  IMPORTED_ADDED: (name: string, takeId: number) => `Imported ${name} · added as ${takeId}`,
  IMPORT_FAILED_TITLE: "This package can't be used",
  // Final (m4-wording §5.4; ADR 0170: a timed-out import may still finish in the engine).
  IMPORTING: (name: string) => `Importing ${name}…`,
  IMPORT_STOPPED_TITLE: "The import didn't finish",
  IMPORT_UNREADABLE: (name: string) => `noPlayout couldn't read ${name}. Copy it to a folder you own, like Downloads, and import it from there.`,
  IMPORT_ENGINE_SILENT: "noPlayout isn't answering, so the import couldn't finish. Try again.",
  IMPORT_TIMED_OUT: (s: number) =>
    `noPlayout didn't answer within ${s} seconds, so the import was stopped. If the package shows up in the library later, it did import; otherwise try again.`,

  // Transport (UI.md §2.1, §2.2; tokens; m4-wording §2 Transport)
  TAKE: 'TAKE',
  TAKE_CUED: (label: string) => `Cued · ${label}`,
  NOTHING_CUED: 'Nothing cued',
  NEXT_STEP: 'NEXT STEP',
  NOTHING_ON_AIR_SUB: 'nothing on air', // WORDING: Usopp to confirm
  ONE_STEP_ON_AIR: '1-step graphics on air',
  LAST_STEP_SUB: (label: string) => `${label} · last step`, // WORDING: Usopp to confirm
  STEP_SUB: (label: string, step: number, count: number) => `${label} · step ${step}/${count}`, // WORDING: Usopp to confirm
  STEP_SUB_OPEN: (label: string, step: number) => `${label} · step ${step}`, // WORDING: Usopp to confirm (graphic declares no step count)
  TAKE_AND_ADVANCE: 'TAKE & ADVANCE',
  THEN_CUES: (label: string) => `then cues ${label} ↓`,
  LAST_ITEM_SUB: 'last item · nothing to cue next',
  OUT: 'OUT',
  OUT_SUB: (label: string) => `${label} · animated`,
  TARGET: 'TARGET',
  TARGET_LINE: (label: string, channel: string, layer: number) => `${label} → ${channel} · Layer ${layer}`,
  TARGET_EMPTY: (layer: number) => `Layer ${layer} is empty: nothing will be replaced`,
  TARGET_REPLACES: (label: string) => `Replaces ${label} on air`, // WORDING: Usopp to confirm
  TARGET_NONE_HINT: 'Select an item or type its Take ID', // WORDING: Usopp to confirm
  CLEAR_LAYER: 'CLEAR LAYER',
  CLEAR_LAYER_SUB: (layer: number) => `Layer ${layer} · cut`,
  CLEAR_ALL: 'CLEAR ALL',
  CLEAR_ALL_SUB: 'all layers · cut',
  HOTKEYS_PAUSED: 'Hotkeys paused while typing',
  HOTKEYS_ICON: '⌨',
  /** The strip badge on a 202 is U2's; the transport only toasts the engine's own sentence. */

  // Restore prompt (UI.md §2.6; visual mockup 06-restore-prompt)
  RESTORE_TITLE: 'Graphics were on air when noPlayout closed. Restore them?',
  RESTORE_FOOTER: 'The rundown and its data are restored either way.',
  RESTORE_STEP: (step: number) => `step ${step}`,
  RESTORE_START_CLEAR: 'Start clear',
  RESTORE: 'Restore',
  RESTORE_KEY: 'Enter',
  /** `failed[]` notes come from the engine verbatim; this heads the toast. */
  RESTORE_PARTIAL: 'Some graphics could not be restored.', // WORDING: Usopp to confirm

} as const;

/** "12 L3 · #11 Carter": the Take ID and the name, as every surface shows an item (UI.md §2.7). */
export function itemLabel(takeId: number, name: string): string {
  return `${takeId} ${name}`;
}

/** "Main · Layer 1 and Video Board · Layer 2" (m4-wording Q3). */
export function onAirPlaces(places: { channel: string; layer: number }[]): string {
  return places.map((p) => `${p.channel} · Layer ${p.layer}`).join(' and ');
}
