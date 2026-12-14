// Every on-screen string of recovery at first air (UI.md rev 4 §2.9 verbatim; §2.5 "Renderer
// restarting"; m4-wording §2 "Transport / monitors / strip"): the standby light and its hover,
// the On-air notes and their full texts, the failover and recovered toasts, the strip-level
// "NDI output restarted" line, "Renderer can't draw", "Preview restarting…". ADR 0131 / ADR-I:
// strings live here, the derivations in `playout/strip/recovery.ts`.

/** "8 min 2 s" (≥ 1 min), "42 s" otherwise; never "08:02", which reads as a clock (§2.9 rules). */
export function duration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const min = Math.floor(total / 60);
  const s = total % 60;
  if (min === 0) return `${s} s`;
  return s === 0 ? `${min} min` : `${min} min ${s} s`;
}

/** The failover's length in the toast: "(0.2 s)". */
export function seconds(ms: number): string {
  const s = ms / 1000;
  return `${s < 10 ? s.toFixed(1) : Math.round(s)} s`;
}

export const recovery = {
  // ---- Standby light (§2.9 table, m4-wording "Standby failed") ---------------------------
  STANDBY_READY: 'Standby ready',
  /** "Standby ready · Scorebug clock not exact" / "… Scorebug timed message not exact" */
  STANDBY_READY_INEXACT_ONE: (graphic: string, timer: string) => `Standby ready · ${graphic} ${timer} not exact`,
  /** "Standby ready · 2 not exact" */
  STANDBY_READY_INEXACT_MANY: (n: number) => `Standby ready · ${n} not exact`,
  /** The engine says inexact without naming a timer (no GAP-H3 detail yet). */
  STANDBY_READY_INEXACT: 'Standby ready · not exact', // WORDING: Usopp to confirm
  STANDBY_REBUILDING: 'Standby rebuilding…',
  STANDBY_NOT_READY: 'Standby not ready · restarting it',
  STANDBY_FAILED: "Standby not ready · couldn't start",
  STANDBY_OFF: 'Standby off',

  STANDBY_HOVER_READY: (channel: string) =>
    `${channel} has a spare renderer holding the same graphics. If ${channel}'s renderer fails, air comes back within 2 s with everything as it was, clocks included.`,
  /** Title of the inexact hover: "▲ Standby ready, but Scorebug's clock isn't exact in it". */
  STANDBY_HOVER_INEXACT_TITLE: (graphic: string, timer: string) =>
    `▲ Standby ready, but ${graphic}'s ${timer} isn't exact in it`,
  STANDBY_HOVER_INEXACT_TITLE_MANY: (n: number) => `▲ Standby ready, but ${n} timers aren't exact in it`, // WORDING: Usopp to confirm
  STANDBY_HOVER_INEXACT_LEAD: (channel: string) =>
    `If ${channel}'s renderer fails again, air comes back within 2 s with the same scores, steps and data.`,
  /** "Scorebug's own clock may come back up to 8 min 2 s behind." */
  STANDBY_HOVER_CLOCK_LINE: (graphic: string, bound: string) =>
    `${graphic}'s own clock may come back up to ${bound} behind.`,
  /** "Scorebug's timed message may differ (it may show again, or be gone)." */
  STANDBY_HOVER_TIMER_LINE: (graphic: string, timer: string) =>
    `${graphic}'s ${timer} may differ (it may show again, or be gone).`,
  /** "Promo's own timing may differ." (no recovery declaration) */
  STANDBY_HOVER_UNDECLARED_LINE: (graphic: string) => `${graphic}'s own timing may differ.`, // WORDING: Usopp to confirm
  STANDBY_HOVER_WHY: (channel: string, time: string) =>
    `Why: ${channel} switched to this standby at ${time}. The new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied.`,
  STANDBY_HOVER_WHY_NO_TIME:
    "Why: the new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied.", // WORDING: Usopp to confirm (switch time unknown)
  STANDBY_HOVER_FIX: (graphic: string) =>
    `To make it exact: in a break, take ${graphic} out and back in (OUT, then TAKE), then set the clock.`,
  STANDBY_HOVER_FIX_TIMER: (graphic: string) =>
    `To make it exact: in a break, take ${graphic} out and back in (OUT, then TAKE).`, // WORDING: Usopp to confirm (no clock to set)
  STANDBY_HOVER_EDITOR: "Clocks built in noPlayout's editor are always exact.",
  STANDBY_HOVER_REBUILDING: (channel: string, time: string) =>
    `${channel} switched to its standby at ${time} and is building a new one. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile.`,
  STANDBY_HOVER_REBUILDING_NO_TIME: (channel: string) =>
    `${channel} is building a new standby. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile.`, // WORDING: Usopp to confirm (switch time unknown)
  STANDBY_HOVER_NOT_READY: (channel: string) =>
    `${channel}'s spare renderer stopped responding, so noPlayout is restarting it.`,
  STANDBY_HOVER_FAILED: (channel: string, tries: number) =>
    `${channel}'s spare renderer couldn't start (${tries} ${tries === 1 ? 'try' : 'tries'}). noPlayout keeps trying. Air is not affected, but if ${channel}'s renderer fails now, noPlayout rebuilds air from scratch (usually 1–3 s). If this stays, send Copy diagnostics.`,
  STANDBY_HOVER_OFF: (channel: string) =>
    `${channel} has no spare renderer (Settings → Outputs → Advanced). A renderer failure rebuilds air from scratch, usually 1–3 s.`,
  /** The top-bar light's hover gains this line (§2.9). */
  STANDBY_LINE_FOR_LIGHT: (text: string) => `Standby: ${text.replace(/^Standby /, '')}`,

  // ---- On-air notes (§2.9 table) ------------------------------------------------------------
  /** "▲ clock may be up to 8 min 2 s behind" */
  NOTE_CLOCK: (timer: string, bound: string) => `▲ ${timer} may be up to ${bound} behind`,
  /** The shorter first tag when a chip carries several notes: "▲ clock up to 8 min 2 s behind". */
  NOTE_CLOCK_SHORT: (timer: string, bound: string) => `▲ ${timer} up to ${bound} behind`,
  /** "▲ timed message may differ" / "▲ item may differ" */
  NOTE_TIMER: (timer: string) => `▲ ${timer} may differ`,
  NOTE_UNDECLARED: '▲ may differ (own timing)',
  /** "▲ "Show message" froze this graphic and was skipped" */
  NOTE_QUARANTINED: (action: string) => `▲ "${action}" froze this graphic and was skipped`,
  /** "+1" after the first tag. */
  NOTE_MORE: (n: number) => `+${n}`,

  NOTE_TITLE_CLOCK: (graphic: string, timer: string, bound: string) =>
    `▲ ${graphic} ${timer} may be up to ${bound} behind`,
  NOTE_TITLE_TIMER: (graphic: string, timer: string) => `▲ ${graphic} ${timer} may differ`,
  NOTE_TITLE_UNDECLARED: (graphic: string) => `▲ ${graphic} may differ (own timing)`, // WORDING: Usopp to confirm
  NOTE_TITLE_QUARANTINED: (graphic: string, action: string) =>
    `▲ "${action}" froze ${graphic} and was skipped`, // WORDING: Usopp to confirm
  NOTE_SWITCHED: (channel: string, time: string) => `${channel} switched to its standby at ${time}.`,
  NOTE_SWITCHED_NO_TIME: (channel: string) => `${channel} switched to its standby.`, // WORDING: Usopp to confirm (switch time unknown)
  NOTE_CLOCK_BODY: (graphic: string, bound: string) =>
    `${graphic} was rebuilt from the show's record; its own clock can't be copied, so it may show up to ${bound} more time left than the real clock. Scores, steps and data are exact.`,
  NOTE_CLOCK_NOW: 'Now: set the clock to the arena clock.',
  NOTE_CLOCK_BREAK: (graphic: string) =>
    `In a break: take ${graphic} out and back in to clear this note, then set the clock.`,
  NOTE_CLOCK_BOX: (graphic: string) =>
    `Setting the clock fixes what's on air, but this note stays until ${graphic} is taken again: noPlayout can't read the graphic's own clock to check it.`,
  NOTE_TIMER_BODY: (graphic: string, timer: string) =>
    `${graphic} was rebuilt from the show's record; its ${timer} can't be copied. Its ${timer} may show again or be gone until it's taken again. Scores, steps and data are exact.`,
  NOTE_UNDECLARED_BODY: (graphic: string, age: string) =>
    `noPlayout doesn't know what this graphic times by itself. It was rebuilt ${age} after it was taken.`,
  NOTE_UNDECLARED_BODY_NO_AGE: "noPlayout doesn't know what this graphic times by itself.", // WORDING: Usopp to confirm (age unknown)
  NOTE_QUARANTINED_BODY: (graphic: string, action: string) =>
    `Both copies froze while running ${action}, so noPlayout brought ${graphic} back without it. Check the graphic before using that action again.`,
  NOTE_OPEN_HEALTH: 'Open Health',

  // ---- Strip-level lines and overlays --------------------------------------------------------
  /** "▲ NDI output restarted at 14:58:12: a sender stopped responding. Receivers reconnect on their own." */
  NDI_RESTARTED: (time: string) =>
    `▲ NDI output restarted at ${time}: a sender stopped responding. Receivers reconnect on their own.`,
  NDI_RESTARTED_MS: 60_000,
  CANT_DRAW: (channel: string) =>
    `${channel}'s renderer can't draw. The output is holding its last frame; noPlayout keeps trying.`,
  CANT_DRAW_LIGHT: "renderer can't draw",
  HEALTH_BUTTON: 'Health',
  COLD_RESTORE: 'Renderer restarted, restoring graphics…',
  RECOVERED_TOAST: (channel: string, time: string) =>
    `${channel} recovered at ${time}. Graphics are back on their last step.`,

  // ---- Failover toast (§2.9 "After a failover") -------------------------------------------
  FAILOVER_TOAST: (channel: string, time: string, length: string) =>
    `${channel} switched to its standby at ${time} (${length}).`,
  FAILOVER_EXACT: 'Scores, steps and data are exact.',
  FAILOVER_ALL_EXACT: 'Everything is as it was.',
  /** "▲ Scorebug clock may be up to 8 min 2 s behind: set it now." */
  FAILOVER_CLOCK_LINE: (graphic: string, timer: string, bound: string) =>
    `▲ ${graphic} ${timer} may be up to ${bound} behind: set it now.`,
  /** "▲ Ticker may show a different item." */
  FAILOVER_TIMER_LINE: (graphic: string, timer: string) => `▲ ${graphic} may show a different ${timer}.`,
  FAILOVER_UNDECLARED_LINE: (graphic: string) => `▲ ${graphic} may differ (own timing).`, // WORDING: Usopp to confirm
  FAILOVER_TAIL: 'Details stay on the On-air strip · Health has the log',
  FAILOVER_TOAST_MS: 8000,
  RECOVERED_TOAST_MS: 5000,

  // ---- Preview monitor ----------------------------------------------------------------------
  PREVIEW_RESTARTING: '⟳ Preview restarting…',
  PREVIEW_RESTARTING_NOTE: 'Usually a few seconds. Air is not affected; TAKE still works.',
  /** Final (Usopp, t_dbdb3595 #4769: "Preview is off · Air is not affected. Turn it on in Settings → General."),
   *  shown on two lines as he asked when the overlay has room: the reassurance first, then the way back. */
  PREVIEW_OFF: 'Preview is off · Air is not affected.',
  PREVIEW_OFF_HOW: 'Turn it on in Settings → General.',
  PREVIEW_UNAVAILABLE: 'Preview unavailable',

  // ---- Renderer restarting badge (m4-wording: a 202 answer) --------------------------------
  RENDERER_RESTARTING_BADGE: '⟳ Renderer restarting · command accepted',
  RENDERER_RESTARTING_HOVER: (channel: string) =>
    `${channel}'s renderer is restarting. noPlayout accepted the command; air shows it when the renderer is back, usually within a few seconds.`,
} as const;
