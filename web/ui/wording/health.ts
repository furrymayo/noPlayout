// Every on-screen string of Health beyond the M2 block already in `web/ui/health.ts` (ADR 0131
// / ADR-I; UI.md rev 4 §6, §2.9; mockups r3 p.22, r4 p.11; Usopp's M4 wording pass
// `design/m4-wording.md` §2 "Health"). UI.md text verbatim where it exists; mockup-drawn text
// carries its page; the rest is marked.

export const health = {
  TITLE: 'Health',
  /** r4 p.11 top bar: "Read-only · counters since 14:00:05". */
  READ_ONLY: 'Read-only',
  COUNTERS_SINCE: (time: string) => `Counters since ${time}`,
  COPY_DIAGNOSTICS: 'Copy diagnostics',
  OPEN_IN_WINDOW: '⧉ Open in window',
  RESET_COUNTERS: 'Reset counters',

  // Metric tiles (r4 p.11).
  METRIC_FRAME_RATE: 'Frame rate',
  METRIC_OF: (nominal: string) => `of ${nominal}`,
  METRIC_DROPPED: 'Dropped',
  METRIC_SINCE_RESET: 'since reset',
  METRIC_LAST: (time: string) => `last ${time}`,
  METRIC_DUPLICATED: 'Duplicated',
  METRIC_RENDER_TIME: 'Render time',
  METRIC_MS: (ms: string) => `${ms} ms`,
  METRIC_AVG_OF: (budget: string) => `avg of ${budget} ms`,
  METRIC_MEMORY: 'Memory',
  METRIC_MB: (mb: number) => `${mb} MB`,
  METRIC_RENDERER: 'renderer',
  METRIC_RESTARTS: 'Restarts',
  METRIC_FAILOVERS: 'Failovers',

  // Outputs table (UI.md §6).
  OUTPUT: 'Output',
  STATUS: 'Status',
  RECEIVERS: 'Receivers',
  OFF: 'Off',
  NONE: '—',
  /** r4 p.11 compact card: "Outputs: NDI · NOPLAYOUT Video Board FILL / KEY · Sending · 1 · Recovery: standby ready, nothing on air". */
  COMPACT_OUTPUTS: (line: string) => `Outputs: ${line}`,
  COMPACT_RECOVERY: (standby: string) => `Recovery: ${standby}, nothing on air`,

  // Recovery block (UI.md §6 rev 4, §2.9; m4-wording §2).
  RECOVERY: 'Recovery',
  COL_ON_AIR: 'On air',
  COL_COPY_ON_AIR: 'Copy on air',
  COL_COPY_IN_STANDBY: 'Copy in standby',
  COL_RESTORE: 'Restore after a crash',
  COPY_LIVE: 'Live',
  COPY_CHECKPOINT: 'From checkpoint · exact',
  COPY_REBUILT_EXACT: (time: string) => `Rebuilt ${time} · exact`,
  COPY_REBUILT_CLOCK: (time: string, bound: string) => `Rebuilt ${time} · clock up to ${bound} behind`,
  COPY_REBUILT_TIMER: (time: string, timer: string) => `Rebuilt ${time} · ${timer} may differ`,
  COPY_REBUILT_SEVERAL: (time: string, n: number) => `Rebuilt ${time} · ${n} not exact`,
  COPY_REBUILT_UNDECLARED: (time: string) => `Rebuilt ${time} · may differ (own timing)`,
  COPY_REBUILDING: 'Rebuilding…',
  /** "1,284 actions · ≈ 0.4 s" */
  RESTORE_CELL: (actions: string, seconds: string) => `${actions} actions · ≈ ${seconds} s`,
  FIX_LINE: 'Fix: take the graphic out and back in during a break.',
  PAGE_LAG: (parts: string) => `Page lag: ${parts}`,
  PAGE_PROGRAM: 'program',
  PAGE_STANDBY: 'standby',
  PAGE_PREVIEW: 'preview',
  LAG_MS: (ms: number) => `${ms} ms`,
  JOURNAL_NOTE: (graphic: string, seconds: string, actions: string) =>
    `▲ Restoring ${graphic} after a crash would take about ${seconds} s (${actions} actions kept). Nothing is dropped; re-taking ${graphic} in a break resets this.`,
  CHECKPOINT_DISCARDED: (graphic: string, time: string) =>
    `▲ ${graphic} · Designed: 1 checkpoint discarded at ${time} and restored from its start instead; air not affected. This is a bug in the graphic or in noPlayout: please send Copy diagnostics.`,
  CHECKPOINT_OVERDUE: (graphic: string, seconds: number) =>
    `▲ ${graphic} · Designed: no checkpoint for ${seconds} s (it's busy); restore would replay more.`,
  QUARANTINED: (action: string, graphic: string) =>
    `▲ "${action}" froze this graphic and was skipped. Both copies froze while running ${action}, so noPlayout brought ${graphic} back without it. Check the graphic before using that action again.`,
  CANT_DRAW: (channel: string, tries: number) =>
    `● ! ${channel}'s renderer can't draw (${tries} ${tries === 1 ? 'try' : 'tries'}). The output is holding its last frame; noPlayout keeps trying.`,
  JOURNAL_COUNT_NOTE: (graphic: string, actions: string) => `▲ ${graphic} has ${actions} actions kept. Nothing is dropped; re-taking ${graphic} in a break resets this.`, // WORDING: Usopp to confirm (measured restore time unavailable)
  RESTORE_ACTIONS: (actions: string) => `${actions} actions`, // WORDING: Usopp to confirm (no calibrated replay-time estimate on the wire)
  RESTORING: (channel: string) => `Renderer restarted, restoring ${channel}'s graphics…`, // WORDING: Usopp to confirm (UI.md §2.2 gives the monitor overlay "Renderer restarted, restoring graphics…")

  // Standby light texts (UI.md §2.9 table, strip column; the Recovery header reuses them).
  STANDBY_READY: 'Standby ready',
  STANDBY_READY_INEXACT: (what: string) => `Standby ready · ${what} not exact`,
  STANDBY_READY_SEVERAL: (n: number) => `Standby ready · ${n} not exact`,
  STANDBY_REBUILDING: 'Standby rebuilding…',
  STANDBY_RESTARTING: 'Standby not ready · restarting it',
  STANDBY_FAILED: "Standby not ready · couldn't start",
  STANDBY_OFF: 'Standby off',
  /** Ready-inexact without GAP-H3's per-timer detail (the timer's name isn't on the wire yet). */
  STANDBY_READY_INEXACT_UNKNOWN: 'Standby ready · not exact', // WORDING: Usopp to confirm
  TIMER_UNDECLARED: 'may differ (own timing)',
  /** "(up to 19 min 32 s)" after a clock's name in the header line (r4 p.11). */
  UP_TO: (bound: string) => `(up to ${bound})`,
  TIMER_CLOCK: 'clock',
  TIMER_TIMED_MESSAGE: 'timed message',
  TIMER_ITEM: 'item',

  // Remote control block (UI.md §6; r3 p.22; r4 p.11).
  REMOTE_TITLE: 'Remote control',
  REMOTE_CONTROLLERS: (n: number) => `${n} ${n === 1 ? 'controller' : 'controllers'} connected (WebSocket)`,
  REMOTE_LAST_COMMAND: (time: string, text: string) => `last command ${time} "${text}"`,
  REMOTE_HTTP: (perMin: number) => `HTTP · ${perMin} ${perMin === 1 ? 'request' : 'requests'}/min`,
  REMOTE_UNKNOWN: (n: number, list: string) => `${n} unknown Take ${n === 1 ? 'ID' : 'IDs'} (${list})`,
  ROSSTALK_OFF: 'RossTalk listener · off',
  ROSSTALK_ON: (port: number, clients: number) =>
    `RossTalk listener · port ${port} · ${clients} ${clients === 1 ? 'controller' : 'controllers'}`,
  ROSSTALK_FAILED: (reason: string) => `RossTalk listener · not listening: ${reason}`,
  LISTENER_FAILED: (reason: string) => `API · not listening: ${reason}`, // WORDING: Usopp to confirm (UI.md §4 names the port error; Health "logs it")

  // Events (UI.md §6; r3 p.22; m4-wording §2).
  EVENTS: 'Events',
  EVENTS_NEWEST_FIRST: 'newest first',
  EVENT_SETTINGS_APPLIED: 'Settings applied',
  EVENT_UNKNOWN_TAKE_ID: (n: number) => `Remote: Take ID ${n} not found (nothing taken)`,
  EVENT_RUNTIME_FOUND: 'NDI Runtime found (Check again); outputs starting',
  EVENT_PORT_IN_USE: (reason: string) => `API listener couldn't start: ${reason}`, // WORDING: Usopp to confirm (shape of the RossTalk line)
  EVENT_ROSSTALK_ON: (port: number) => `RossTalk listener on, port ${port}`,
  EVENT_ROSSTALK_FAILED: (reason: string) => `RossTalk listener couldn't start: ${reason}`,
  EVENT_STANDBY_INEXACT: (channel: string, what: string) => `${channel} standby ready, not exact: ${what}`,
  EVENT_STANDBY_READY: (channel: string) => `${channel} standby ready`, // WORDING: Usopp to confirm
  EVENT_FAILOVER: (channel: string, seconds: string, reason: string) =>
    `${channel} switched to standby in ${seconds} s: ${reason}`,
  EVENT_RENDERER_RESTARTED: (channel: string) => `${channel} renderer restarted; graphics restored`, // WORDING: Usopp to confirm (UI.md §6 gives the "no heartbeat for 2 s" example; the reason isn't on the wire)
  EVENT_OUTPUT_RESTARTED: (reason: string) => `NDI output restarted: ${reason}`,
  EVENT_CANT_DRAW: (channel: string, tries: number) => `${channel}: renderer can't draw (${tries} tries)`,
  EVENT_SETTINGS_REJECTED: (reason: string) => `Settings rejected: ${reason}`, // WORDING: Usopp to confirm
  EVENT_DEGRADED: 'Settings not fully applied',
} as const;

// Health/status wording inventory for Usopp; snapshot alongside the shell's wording tables.
export const healthWording = {
  ENGINE_STARTING: 'Engine: starting…', // WORDING: Usopp to confirm
} as const;
