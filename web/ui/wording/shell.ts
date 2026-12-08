// Every on-screen string of the shell (ADR 0131 / ADR-I): top bar, menus, engine states,
// banners, toasts, dialogs. UI.md rev 4 words verbatim where they exist (§0.2, §2.6, §4.1);
// the rest is Usopp's M4 wording pass (design/m4-wording.md, final). `wording.test.ts`
// snapshots the whole list for his card.

export const shell = {
  APP_NAME: 'noPlayout',

  // Mode switch (UI.md §0.2; G2 (a): only PLAYOUT is rendered until M5, `shell/modes.ts`).
  MODE_LABEL: 'Mode', // WORDING: Usopp to confirm (accessibility label)
  TOAST_DISMISS: 'Dismiss', // WORDING: Usopp to confirm (accessibility label)
  MODE_EDIT: 'EDIT',
  MODE_PLAYOUT: 'PLAYOUT',

  // Show menu (m4-wording Q4).
  SHOW_LABEL: 'Show',
  SHOW_MENU_NEW: 'New show…',
  SHOW_MENU_OPEN: 'Open show ▸',
  SHOW_MENU_SAVE_AS: 'Save as…',
  SHOW_MENU_RENUMBER: 'Renumber…',
  SHOW_MENU_NO_OTHER: 'No other shows in the shows folder',
  UNTITLED_SHOW: 'Untitled show',
  NEW_SHOW_TITLE: 'New show',
  NEW_SHOW_NAME_LABEL: 'Name',
  NEW_SHOW_BUTTON: 'Create', // WORDING: Usopp to confirm
  SAVE_AS_TITLE: 'Save as',
  SAVE_AS_BUTTON: 'Save as',
  /** Open/New while on air (m4-wording §2): engine text, then the count line. */
  // WORDING: Usopp to confirm (count sentence centralized from the Show menu).
  ON_AIR_COUNT: (count: number, channels: readonly string[]) =>
    `${count} ${count === 1 ? 'graphic is' : 'graphics are'} on air on ${channels.join(' and ')}.`,
  ON_AIR_TITLE: 'Graphics are on air',
  ON_AIR_BUTTON_OPEN: 'Clear all and open',
  ON_AIR_BUTTON_NEW: 'Clear all and start new show',
  OPEN_FAILED_TITLE: (show: string) => `Can't open "${show}"`,
  OPEN_FAILED_FOOTER: (current: string) => `${current} stays open.`,

  // Output lights (UI.md §0.2, §2.5).
  LIGHT_RUNTIME_MISSING: 'NDI Runtime not installed',
  LIGHT_DEGRADED: 'Settings not fully applied',
  /** "Video Board · NDI Runtime not installed" */
  LIGHT_REASON: (channel: string, reason: string) => `${channel} · ${reason}`,

  // ⚙ menu (UI.md §0.2; "Data sources" not at first air, §0.7).
  GEAR_MENU_LABEL: 'Menu', // WORDING: Usopp to confirm (accessibility label)
  GEAR_SETTINGS: 'Settings',
  GEAR_HEALTH: 'Health',
  GEAR_OUTPUT_SETUP: 'Output setup…',
  GEAR_COPY_DIAGNOSTICS: 'Copy diagnostics',
  GEAR_ABOUT: 'About',
  /** m4-wording §2 Diagnostics copied. */
  DIAGNOSTICS_COPIED: 'Diagnostics copied. Paste them into your message.',
  DIAGNOSTICS_COPY_FAILED: "Diagnostics couldn't be copied. Try again.", // WORDING: Usopp to confirm

  // Engine states (plan §4.1, m4-wording §2 "Shell / startup").
  ENGINE_TOKEN_REQUIRED: 'Access key changed. Open Settings › Remote to use the new key.', // WORDING: Usopp to confirm (D14)
  ENGINE_STARTING: 'noPlayout is starting…',
  ENGINE_NOT_ANSWERING: '● ! Playout engine not answering · retrying',
  ENGINE_NOT_ANSWERING_HOVER:
    "This window lost contact with noPlayout's playout engine. TAKE, OUT and the monitors don't work until it answers. Check what's on air on your switcher.",
  ENGINE_STOPPED: 'noPlayout has stopped. Restart it to continue.',
  ENGINE_ATTACHED_NO_TOKEN:
    "noPlayout is already open in another window. Use that window: this one can't control playout.",
  ENGINE_ATTACHED_NO_TOKEN_BUTTON: 'Close this window',

  // Banners (UI.md §2.6 items 2–3, §4.1 rows 7–8).
  BANNER_REJECTED: (savedAt: string, rejected: string) =>
    `Some settings couldn't be used, so noPlayout loaded your last good settings (saved ${savedAt}). Rejected: ${rejected}.`,
  BANNER_REJECTED_NO_TIME: (rejected: string) =>
    `Some settings couldn't be used, so noPlayout loaded your last good settings. Rejected: ${rejected}.`, // WORDING: Usopp to confirm (no last-good time known)
  // WORDING: Usopp to confirm (defaults fallback, not last-good recovery).
  BANNER_REJECTED_DEFAULTS: (rejected: string) =>
    `Some settings couldn't be used, so noPlayout loaded the default settings. Rejected: ${rejected}. Open Settings to check your outputs.`,
  BANNER_OPEN_SETTINGS: 'Open Settings',
  BANNER_DETAILS: 'Details',
  BANNER_DISMISS: 'Dismiss',
  BANNER_NEWER: (savedAt: string) =>
    `These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings (${savedAt}). Changes you make aren't saved until you choose to replace them.`,
  BANNER_NEWER_NO_TIME:
    "These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings. Changes you make aren't saved until you choose to replace them.", // WORDING: Usopp to confirm (no last-good time known)
  BANNER_NEWER_REPLACE: 'Replace settings…',
  NEWER_CONFIRM_TITLE: 'Replace settings written by a newer noPlayout?',
  NEWER_CONFIRM_BODY: 'A copy is kept in Backups.',
  NEWER_CONFIRM_BUTTON: 'Replace settings',
  BANNER_DEGRADED_TITLE: 'Settings not fully applied.',
  /** The engine's own sentence(s) for the failed step follow the title. */
  BANNER_DEGRADED_SAVED: "Your saved settings didn't change.",
  BANNER_DEGRADED_REAPPLY: 'Reapply saved settings',
  TOAST_MIGRATED: (version: string) =>
    `Settings updated for noPlayout ${version}. A backup of the old file was kept.`,
  TOAST_MIGRATED_SHOW_BACKUP: 'Show backup',
  TOAST_REAPPLIED: 'Settings applied',
  DETAILS_TITLE: 'Details',
  DETAILS_COPY: 'Copy diagnostics',

  // Dialog buttons (m4-wording W6: Cancel is the default on destructive questions).
  BUTTON_CANCEL: 'Cancel',
  BUTTON_OK: 'OK',
  BUTTON_CLOSE: 'Close',

  // Full-page views (UI.md §4: ✕ closes).
  PAGE_CLOSE: 'Close',
  PAGE_SETTINGS: 'Settings',
  PAGE_HEALTH: 'Health',
  PAGE_OUTPUT_SETUP: 'Output setup',
  PAGE_PLAYOUT: 'Playout',
} as const;

/** The channel's rejected entry as the banner lists it: "Video Board → NDI source name was empty". */
export function rejectedLine(reason: string): string {
  return reason;
}
