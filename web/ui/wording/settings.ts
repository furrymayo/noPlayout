// Every on-screen string of Settings (ADR 0131 / ADR-I; UI.md rev 4 §4, §4.1, §0.6; mockups
// r3 p.15–17, r4 p.14–15; Usopp's M4 wording pass `design/m4-wording.md` §2 "Settings").
// UI.md text verbatim where it exists; mockup-drawn text carries its page; the rest is marked.

export const settings = {
  TITLE: 'Settings',

  // Nav (UI.md §4).
  NAV_GENERAL: 'General',
  NAV_OUTPUTS: 'Outputs',
  NAV_HOTKEYS: 'Hotkeys',
  NAV_REMOTE: 'Remote control',
  NAV_STORAGE: 'Storage',
  NAV_DIAGNOSTICS: 'Diagnostics',
  NAV_ABOUT: 'About',

  ADVANCED: 'Advanced',

  // Apply bar (UI.md §4).
  APPLY: 'Apply',
  DISCARD: 'Discard',
  /** "2 changes", "1 change", "No changes". */
  CHANGES: (n: number) => (n === 0 ? 'No changes' : n === 1 ? '1 change' : `${n} changes`),
  /** "Fix 1 error to apply" (r3 p.15). */
  FIX_ERRORS: (n: number) => `Fix ${n} ${n === 1 ? 'error' : 'errors'} to apply`,
  APPLIED_TOAST: 'Settings applied',
  /** m4-wording §2: Esc/✕ with unapplied changes. */
  DISCARD_TITLE: (n: number) => `Discard ${n === 1 ? '1 change' : `${n} changes`}?`,
  DISCARD_BODY: "They aren't applied. What's running now stays as it is.",
  KEEP_EDITING: 'Keep editing',
  DISCARD_BUTTON: 'Discard',
  CHANGED_TAG: 'changed', // r3 p.15

  // Outcomes (UI.md §4.1; the engine's sentences are shown verbatim, these are the buttons).
  OUTCOME_DETAILS: 'Details',
  OUTCOME_OPEN_FOLDER: 'Open folder',
  OUTCOME_RELOAD_KEEP: (n: number) => `Reload and keep my ${n === 1 ? '1 change' : `${n} changes`}`,
  OUTCOME_DISCARD_MINE: 'Discard mine',
  OUTCOME_REAPPLY: 'Reapply saved settings',
  /** Row 8 (UI.md §4.1): "Running now: Main as saved · Video Board with no NDI output · Remote control as saved". */
  RUNNING_NOW: (lines: string) => `Running now: ${lines}`,
  RUNNING_AS_SAVED: (resource: string) => `${resource} as saved`,
  DETAILS_TITLE: 'Details',
  CLOSE: 'Close',
  CANCEL: 'Cancel',

  // Restart / removal confirm (UI.md §4 rules; m4-wording G9).
  RESTART_TITLE: (channel: string) => `Apply and restart ${channel}?`, // WORDING: Usopp to confirm (UI.md gives the body and buttons only)
  RESTART_BODY: (channel: string, n: number) =>
    `${channel} has ${n} ${n === 1 ? 'graphic' : 'graphics'} on air. Applying restarts ${channel}'s renderer: its outputs go blank briefly, then the graphics come back on their current step.`,
  NOT_AFFECTED: (others: string) => `${others} is not affected.`,
  NOT_AFFECTED_PLURAL: (others: string) => `${others} are not affected.`,
  RESTART_BUTTON: (channel: string) => `Apply and restart ${channel}`,

  // General (UI.md §4 table; r3 p.17).
  GENERAL_OPEN_LAST_SHOW: 'Open the last show on start',
  GENERAL_PREVIEW_MONITORS: 'Preview monitors',
  // D-056/D-058 hints, final (Usopp, t_dbdb3595 #4769 adjusted for D-058 in t_0b5dd061 #4779).
  GENERAL_PREVIEW_MONITORS_HINT_AUTO_OFF: 'Off by default on every computer for now, to keep air running smoothly.',
  /** Shown while previews are switched on by hand. Drop it (don't reword it) once D-056 option A ships. */
  GENERAL_PREVIEW_MONITORS_HINT_MANUAL_ON: 'On by your choice. Previews can slow air output.',
  GENERAL_CLOCK_24H: '24-hour clock',
  GENERAL_AFTER_TAKE: 'After TAKE, select the next item',
  GENERAL_NEW_ITEM_TAKE_ID: 'New items get Take ID',
  RULE_NEXT_FREE: 'Next free after the item above',
  RULE_HIGHEST_PLUS_ONE: 'Highest + 1',
  GENERAL_NEW_ITEMS_LIVE: 'New rundown items: Live updates on',
  GENERAL_NEW_ITEMS_LIVE_HINT: '(off = frozen)',
  GENERAL_UI_SIZE: 'UI size',
  UI_SIZE: (percent: number) => `${percent}%`,

  // Outputs (UI.md §4; r3 p.15).
  OUTPUTS_FORMAT: 'Format',
  OUTPUTS_ALL_CHANNELS: 'All channels',
  RUN_SETUP_AGAIN: 'Run output setup again',
  ADD_CHANNEL: '+ Add channel',
  UP_TO_FOUR: 'Up to 4 channels',
  RENAME_CHANNEL: 'Rename',
  REMOVE_CHANNEL: 'Remove channel',
  CHANNEL_FORMAT: 'Format for this channel',
  SAME_AS_SHOW: (format: string) => `Same as show (${format})`,
  LAYERS: 'Layers',
  LAYERS_RANGE: 'Choose 1–998 layers.',
  /** r3 p.15 collapsed Advanced summary. */
  OUTPUTS_ADVANCED_SUMMARY: (fill: string) => `fill type (${fill}), format for this channel, layers`,
  NDI_FIRST: 'NDI® output',
  NDI: 'NDI output',
  /** The compact card line (r4 p.11 style): "NDI · NOPLAYOUT Main · Fill + Alpha". */
  CARD_LINE: (source: string, mode: string) => `NDI · ${source} · ${mode}`,
  MODE_FILL_ALPHA_SHORT: 'Fill + Alpha',
  MODE_SEPARATE_SHORT: 'Separate Fill & Key',

  // Hotkeys (UI.md §4, §0.6; r3 p.16).
  HOTKEYS_ACTION: 'Action',
  HOTKEYS_KEY: 'Key',
  HOTKEYS_ALSO_TYPING: 'Also while typing',
  HOTKEYS_CHANGE: 'Change',
  HOTKEYS_FIXED: 'fixed',
  ACTION_TAKE: 'TAKE',
  ACTION_TAKE_AND_ADVANCE: 'TAKE & ADVANCE',
  ACTION_TAKE_AND_ADVANCE_SUB: 'take, then cue the next rundown item',
  ACTION_NEXT_STEP: 'NEXT STEP',
  ACTION_OUT: 'OUT',
  ACTION_SELECT_PREVIOUS: 'Select previous',
  ACTION_SELECT_NEXT: 'Select next',
  ACTION_CLEAR_ALL: 'CLEAR ALL (cuts)',
  /** The engine's label in a conflict line ("Shift+Esc is already CLEAR ALL"). */
  ACTION_CLEAR_ALL_PLAIN: 'CLEAR ALL',
  UI_SCALE_RULE: 'Choose a scale greater than zero.',
  ACTION_SEND_PENDING: 'Send pending changes',
  ACTION_TAKE_ID_ENTRY: 'Take ID entry',
  TAKE_ID_ENTRY_KEYS: '0–9 · Enter · ⌫',
  TAKE_ID_ENTRY_TYPING: '— (digits type in fields)',
  OUT_TYPING: 'Esc, Esc (first leaves the field)',
  CLEAR_ALL_TYPING: 'Esc, ⇧Esc',
  SAME_KEY: 'same',
  NO_ALTERNATE: '—',
  KEY_LAYOUT: 'Key layout',
  LAYOUT_STANDARD: 'Standard (Space / → / Esc)',
  LAYOUT_NUMPAD: 'XPression-style number pad',
  LAYOUT_NUMPAD_NOTE:
    'Number pad: digits + Enter cue · + TAKE · * TAKE & ADVANCE · . NEXT STEP · − OUT. The standard keys keep working.', // r3 p.16
  /** m4-wording §2 Hotkey capture. */
  CAPTURE_PROMPT: (action: string) => `Press the new key for ${action}…`,
  CAPTURE_CANCEL: 'Cancel',
  /** The engine's conflict text ("→ is already NEXT STEP") composed the same way here. */
  CONFLICT: (key: string, action: string) => `${key} is already ${action}`,
  RESERVED_KEY: 'This key is used for Take ID entry.',
  RESET_DEFAULTS: 'Reset to defaults',
  // Test box (m4-wording §2).
  TEST_BOX_LABEL: 'Test a key: click here, then press it',
  TEST_BOX_LAST: (chord: string) => `Last key: ${chord}`,
  TEST_BOX_IDLE: 'Last key: —',
  TEST_BOX_NOTE: 'Pressed a key and nothing showed? The system kept it.',
  GRAB_NOTE_MAC:
    'macOS uses Ctrl+Space to switch keyboard input sources, so Ctrl+Space TAKE may never reach noPlayout. Turn that shortcut off in System Settings → Keyboard → Keyboard Shortcuts → Input Sources, or use Space for TAKE.',
  GRAB_NOTE_LINUX:
    "Some Linux input methods (fcitx, ibus) take Ctrl+Space, so Ctrl+Space TAKE may never reach noPlayout. Turn that shortcut off in the input method's settings, or use Space for TAKE.",
  // Take ID keys table (m4-wording §2).
  TAKE_ID_KEYS_TITLE: 'Take ID keys',
  TAKE_ID_KEYS_HELP: 'one key calls one numbered item (for keyboards and Stream Decks that send keys)', // r3 p.16
  TAKE_ID_KEYS_KEY: 'Key',
  TAKE_ID_KEYS_TAKE_ID: 'Take ID',
  TAKE_ID_KEYS_ITEM: 'Item',
  TAKE_ID_KEYS_DOES: 'Does',
  DOES_CUE: 'Cue',
  DOES_CUE_AND_TAKE: 'Cue and TAKE',
  ADD_TAKE_ID_KEY: '+ Add Take ID key',
  TAKE_ID_KEYS_NOTE: 'Saved with the show. Follows the number, so renumbering moves it.', // r3 p.16
  NO_ITEM: (n: number) => `no item ${n} in this show`,
  REMOVE_KEY: 'Remove',
  /** "Press a key for Take ID 10…" (the add row captures a key the same way as Change). */
  CAPTURE_TAKE_ID_KEY: (n: number) => `Press the key for Take ID ${n}…`, // WORDING: Usopp to confirm
  TAKE_ID_KEY_NO_SHOW: 'Open a show to add Take ID keys.', // WORDING: Usopp to confirm

  // Remote control (UI.md §4; r3 p.16; m4-wording §2).
  REMOTE_TITLE: 'Remote control',
  API_ADDRESS: 'API address',
  COPY: 'Copy',
  OPEN_API_DOCS: 'Open API docs ↗',
  COMPANION_HINT: 'In Companion, use an HTTP or OGraf connection with this address.', // r3 p.16
  /** GAP-H5 lines. */
  CONTROLLERS: (n: number) => `${n} ${n === 1 ? 'controller' : 'controllers'} connected`,
  LAST_COMMAND: (time: string, text: string) => `last command ${time} "${text}"`,
  FIRE_TITLE: 'Fire by Take ID',
  FIRE_HELP: 'Each rundown item can be called by its number. Copy a line into a Companion button.', // r3 p.16
  FIRE_BUTTON_DOES: 'Button does',
  FIRE_REQUEST: (n: number) => `Request (example: Take ID ${n})`,
  FIRE_CUE: (n: number) => `Cue ${n} on Preview`,
  FIRE_TAKE: (n: number) => `Cue ${n} and TAKE`,
  FIRE_NEXT: (n: number) => `Next step of ${n}`,
  FIRE_OUT: (n: number) => `Take ${n} off air`,
  FIRE_CUED: 'TAKE / NEXT / OUT (whatever is cued)',
  TRY_LABEL: 'Try a Take ID',
  TRY_BUTTON: 'Look up',
  TRY_FOUND: (item: string, channel: string, layer: number) => `${item} → ${channel} · Layer ${layer}`,
  TRY_NOTE: 'Looks up only: nothing goes to air.',
  TRY_INVALID: 'Take IDs are whole numbers from 1 to 9999.', // m4-wording §3 NO_ITEM_WITH_THAT_NUMBER (shortened for the field)
  PORT: 'Port',
  PORT_RANGE: 'Choose a port from 1024 to 65535.',
  PORT_IN_USE_USE: (port: number) => `Use ${port}`,
  PORT_IN_USE_CHOOSE: 'Choose another',
  PORT_CHOOSE_HINT: 'Pick a port from 1024 to 65535 that nothing else uses, then Apply.',
  WHO_CAN_CONNECT: 'Who can connect',
  SCOPE_ANYONE: 'Anyone on the network',
  SCOPE_LAN: 'Local network only',
  SCOPE_LOCALHOST: 'This computer only',
  ACCESS_TOKEN: 'Access token',
  TOKEN_GENERATE: 'Generate new token',
  TOKEN_COPY: 'Copy',
  TOKEN_CLEAR: 'Remove token', // WORDING: Usopp to confirm
  TOKEN_SET: 'A token is set: controllers must send it.',
  TOKEN_NONE: 'No token: anyone allowed by Who can connect can control noPlayout.',
  TOKEN_RULE: 'Use 16–128 letters, numbers, underscores or dashes.',
  // Access key rotation (D-054 a, common-ui item 4; `POST /api/v1/token/rotate`). Final:
  // m4-wording §5.3 (the key is the engine launch token, loopback only, ADR 0136; renderers and
  // outputs use their own per-launch tokens, so rotation doesn't touch air).
  ACCESS_KEY_TITLE: 'Access key (this computer)',
  ACCESS_KEY_HELP:
    'Programs on this computer, such as Companion or a script, can use this key to control noPlayout. Controllers on other computers use the access token instead. Change the key if it may have been shared.',
  ROTATE_BUTTON: 'Change access key…',
  ROTATE_CONFIRM_TITLE: 'Change the access key?',
  ROTATE_CONFIRM_BODY:
    "The old key stops working at once. Anything on this computer that uses it, such as Companion or a script, can't control noPlayout until you give it the new key. noPlayout's own windows switch over by themselves. Nothing on air changes.",
  ROTATE_CONFIRM_BUTTON: 'Change access key',
  COPY_FAILED: "Couldn't copy. Try again.",
  TAKE_ID_KEY_CONFLICT: 'This key is already in use.', // WORDING: Usopp to confirm
  ROTATE_CANCEL: 'Cancel',
  ROTATE_RESULT: (key: string) =>
    `New access key: ${key}. Copy it now and paste it into Companion or any script on this computer that used the old key. noPlayout doesn't show it again.`,
  ROTATE_COPY: 'Copy key',
  ROTATE_DONE: 'Done',
  CONTROL_TITLE: 'Control',
  ROSSTALK_LABEL: 'RossTalk listener',
  ROSSTALK_SUB: '(XPression-compatible) · off by default',
  ROSSTALK_PORT: 'Port',
  ROSSTALK_HELP:
    "Lets a switcher, DashBoard or Companion's XPression module fire noPlayout as if it were an XPression: CUE / TAKE / NEXT / clear by Take ID. Channels are XPression framebuffers (Main = 1; RossTalk counts from 0).",
  ROSSTALK_SAME_SCOPE: 'Same "who can connect" rule as above.', // r3 p.16
  ROSSTALK_LISTENING: (port: number, clients: number) =>
    `Listening on port ${port} · ${clients} ${clients === 1 ? 'controller' : 'controllers'} connected`,
  ROSSTALK_OFF: 'Off',
  ROSSTALK_FAILED: (reason: string) => `Not listening: ${reason}`,
  ROSSTALK_SAME_PORT: 'Choose another port.',

  // Storage (UI.md §4; r3 p.17; m4-wording §2).
  STORAGE_FOLDER: 'Shows and graphics folder',
  STORAGE_OPEN: 'Open',
  AUTOSAVE_SAVED: 'Saved automatically',
  AUTOSAVE_SAVING: 'Saving…',
  AUTOSAVE_FAILING: (reason: string) => `Not saved: ${reason}`, // WORDING: Usopp to confirm (the engine's SAVE_FAILED text follows)
  LAST_GOOD: (time: string) => `Last good settings saved ${time}`,

  // Diagnostics (UI.md §4; r3 p.17; m4-wording §2).
  COPY_DIAGNOSTICS: 'Copy diagnostics',
  OPEN_LOGS: 'Open logs folder',
  DIAGNOSTICS_HELP:
    'Copies versions, GPU, settings (no passwords or tokens) and the last 500 log lines, ready to paste into a support message.', // r3 p.17
  DIAGNOSTICS_COPIED: 'Diagnostics copied. Paste them into your message.',
  DIAGNOSTICS_COPY_FAILED: "Diagnostics couldn't be copied. Try again.", // WORDING: Usopp to confirm
  LOG_LEVEL: 'Log level',
  LOG_NORMAL: 'Normal (recommended)',
  LOG_DETAILED: 'Detailed',
  LOG_EVERYTHING: 'Everything (troubleshooting)',
  LOG_LEVEL_NOTE: 'Set it back to Normal afterwards: detailed logs grow fast.',

  // About (UI.md §4, §0.5; m4-wording §2).
  ABOUT_VERSION: (version: string) => `noPlayout ${version}`,
  ABOUT_OGRAF: 'Graphics format: OGraf v1, by the EBU (European Broadcasting Union).',
  ABOUT_CEF: 'Graphics are drawn by Chromium, through the Chromium Embedded Framework (CEF).',
  ABOUT_CEF_VERSION: (chromium: string, cef: string) => `Chromium ${chromium} · CEF ${cef}`,
  ABOUT_NDI: 'NDI® is a registered trademark of Vizrt NDI AB',
  ABOUT_LICENCES: 'Open-source licences',
  ABOUT_LICENCES_HIDE: 'Hide licences', // WORDING: Usopp to confirm
} as const;
