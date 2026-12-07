// Every row of the UI.md rev 4 §2.9 tables from GAP-H3/H1/H2/H4 fixtures (plan §3 U2 tests).
import { describe, expect, it } from 'vitest';
import type { ChannelHealthView, InstanceRecovery, OnAirEntry, RecoveryHealth, TimerFlag } from '../../lib/types.ts';
import { duration, seconds } from '../../wording/recovery.ts';
import {
  RecoveryWatcher,
  chipTags,
  entryName,
  ndiRestartLine,
  notesFor,
  programOverlay,
  standbyLight,
} from './recovery.ts';

const lightOf = (...args: Parameters<typeof standbyLight>) => standbyLight(...args)!;

const T0 = Date.UTC(2026, 11, 6, 14, 52, 30);
const now = new Date(T0 + 3000);
const time = (ms: number) => {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
};

const entry = (over: Partial<OnAirEntry> = {}): OnAirEntry => ({
  takeSeq: 1,
  layer: 1,
  instanceId: 'i-scorebug',
  generation: 1,
  label: '10 Scorebug',
  graphicName: 'Basketball – Scorebug',
  itemId: 'item-10',
  takeId: 10,
  phase: 'loaded',
  step: 1,
  stepCount: 1,
  atEnd: false,
  journalLen: 12,
  ...over,
});

const clock: TimerFlag = { label: 'clock', kind: 'clock', behindMs: 482_000, declared: true };
const message: TimerFlag = { label: 'timed message', kind: 'timer', declared: true };
const tickerItem: TimerFlag = { label: 'item', kind: 'timer', declared: true };
const undeclared: TimerFlag = { label: 'own timing', kind: 'timer', replayAgeMs: 370_000, declared: false };

const rec = (timers: TimerFlag[], over: Partial<InstanceRecovery> = {}): InstanceRecovery => ({
  instanceId: 'i-scorebug',
  generation: 1,
  layer: 1,
  cued: false,
  journalLen: 12,
  copyOnAir: { fidelity: timers.length ? 'replayedTimed' : 'replayed', rebuiltAtUtcMs: T0, timers },
  ...over,
});

const recovery = (over: Partial<RecoveryHealth> = {}): RecoveryHealth => ({
  standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 },
  instances: [],
  pages: [],
  ...over,
});

const channel = (r: RecoveryHealth | undefined, over: Partial<ChannelHealthView> = {}): ChannelHealthView =>
  ({ id: '1', name: 'Main', recovery: r, ...over }) as ChannelHealthView;

const ctx = { channelName: 'Main', now, actionName: (id: string) => (id === 'showMessage' ? 'Show message' : id) };

describe('number format (§2.9 wording rules)', () => {
  it.each([
    [482_000, '8 min 2 s'],
    [42_000, '42 s'],
    [60_000, '1 min'],
    [370_000, '6 min 10 s'],
    [0, '0 s'],
  ])('%i ms → %s', (ms, text) => {
    expect(duration(ms)).toBe(text);
  });
  it('failover length: "0.2 s"', () => {
    expect(seconds(200)).toBe('0.2 s');
    expect(seconds(1500)).toBe('1.5 s');
    expect(seconds(12_000)).toBe('12 s');
  });
});

describe('entryName', () => {
  it('drops the Take ID from "10 Scorebug" and the API prefix', () => {
    expect(entryName(entry())).toBe('Scorebug');
    expect(entryName(entry({ label: 'API: Basketball – Scorebug', itemId: undefined, takeId: undefined }))).toBe(
      'Basketball – Scorebug',
    );
    expect(entryName(entry({ label: '12 L3 · #11 Carter', takeId: 12 }))).toBe('L3 · #11 Carter');
  });
});

describe('On-air notes (§2.9 table)', () => {
  it('own clock with its bound', () => {
    const notes = notesFor(entry(), rec([clock]), { ...ctx, switchedAt: T0 });
    expect(notes).toHaveLength(1);
    const n = notes[0]!;
    expect(n.kind).toBe('clock');
    expect(n.tag).toBe('▲ clock may be up to 8 min 2 s behind');
    expect(n.title).toBe('▲ Scorebug clock may be up to 8 min 2 s behind');
    expect(n.body[0]).toBe(`Main switched to its standby at ${time(T0)}.`);
    expect(n.body[1]).toContain('may show up to 8 min 2 s more time left than the real clock');
    expect(n.body[1]).toContain('Scores, steps and data are exact.');
    expect(n.now).toBe('Now: set the clock to the arena clock.');
    expect(n.inBreak).toBe('In a break: take Scorebug out and back in to clear this note, then set the clock.');
    expect(n.box).toContain('this note stays until Scorebug is taken again');
    expect(n.setClock).toBe(true);
  });

  it('other timer, no bound; Ticker page turns', () => {
    const [m] = notesFor(entry(), rec([message]), { ...ctx, switchedAt: T0 });
    expect(m!.tag).toBe('▲ timed message may differ');
    expect(m!.title).toBe('▲ Scorebug timed message may differ');
    expect(m!.body[1]).toContain('may show again or be gone until it\'s taken again');
    expect(m!.setClock).toBe(false);
    expect(m!.tag).not.toContain('behind');
    const ticker = entry({ label: '14 Ticker', takeId: 14, instanceId: 'i-ticker', layer: 5 });
    const [t] = notesFor(ticker, rec([tickerItem], { instanceId: 'i-ticker' }), { ...ctx, switchedAt: T0 });
    expect(t!.tag).toBe('▲ item may differ');
    expect(t!.title).toBe('▲ Ticker item may differ');
  });

  it('two timers on one graphic: first tag short + "+1"', () => {
    const notes = notesFor(entry(), rec([clock, message]), { ...ctx, switchedAt: T0 });
    expect(notes).toHaveLength(2);
    expect(chipTags(notes)).toEqual({ first: '▲ clock up to 8 min 2 s behind', more: '+1' });
    expect(chipTags(notes.slice(0, 1))).toEqual({ first: '▲ clock may be up to 8 min 2 s behind', more: null });
  });

  it('no recovery declaration: age as information, not a bound', () => {
    const promo = entry({ label: '16 Promo', takeId: 16, instanceId: 'i-promo', layer: 4 });
    const [n] = notesFor(promo, rec([undeclared], { instanceId: 'i-promo' }), { ...ctx, switchedAt: T0 });
    expect(n!.tag).toBe('▲ may differ (own timing)');
    expect(n!.body[1]).toBe(
      "noPlayout doesn't know what this graphic times by itself. It was rebuilt 6 min 10 s after it was taken.",
    );
  });

  it('quarantined action names the action', () => {
    const [n] = notesFor(entry(), rec([], { quarantined: { actionId: 'showMessage', atUtcMs: T0 } }), {
      ...ctx,
      switchedAt: T0,
    });
    expect(n!.kind).toBe('quarantined');
    expect(n!.tag).toBe('▲ "Show message" froze this graphic and was skipped');
    expect(n!.body[1]).toBe(
      'Both copies froze while running Show message, so noPlayout brought Scorebug back without it. Check the graphic before using that action again.',
    );
  });

  it('exact copies and absent fields: no note, ever', () => {
    expect(notesFor(entry(), rec([]), ctx)).toEqual([]);
    expect(notesFor(entry(), undefined, ctx)).toEqual([]);
    expect(
      notesFor(entry(), { instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 3 }, ctx),
    ).toEqual([]);
    const live = rec([], {});
    live.copyOnAir = { fidelity: 'live', timers: [] };
    expect(notesFor(entry(), live, ctx)).toEqual([]);
  });

  it('without the switch time the first line drops it (no unix time on screen)', () => {
    const [n] = notesFor(entry(), rec([clock]), ctx);
    expect(n!.body[0]).toBe('Main switched to its standby.');
  });
});

describe('Standby light (§2.9 table; m4-wording failed state)', () => {
  const onAir = [entry(), entry({ label: '14 Ticker', takeId: 14, instanceId: 'i-ticker', layer: 5 })];

  it('exact: neutral dot, plain chip, UI.md hover', () => {
    const l = lightOf(channel(recovery()), { ...ctx, onAir });
    expect(l).toMatchObject({ tone: 'ok', text: 'Standby ready', glyph: '●' });
    expect(l.hover.lines[0]).toBe(
      "Main has a spare renderer holding the same graphics. If Main's renderer fails, air comes back within 2 s with everything as it was, clocks included.",
    );
    expect(l.hover.title).toBe('Standby ready');
  });

  it('ready, inexact: one clock', () => {
    const r = recovery({
      standby: {
        state: 'ready',
        eligibility: 'ready-inexact',
        launchFailures: 0,
        inexact: [{ instanceId: 'i-scorebug', timers: [clock] }],
      },
      lastFailover: { atUtcMs: T0, durationMs: 200, kind: 'warm', reason: 'no heartbeat' },
    });
    const l = lightOf(channel(r), { ...ctx, onAir });
    expect(l.tone).toBe('warn');
    expect(l.text).toBe('Standby ready · Scorebug clock not exact');
    expect(l.hover.title).toBe("▲ Standby ready, but Scorebug's clock isn't exact in it");
    expect(l.hover.lines).toEqual([
      "If Main's renderer fails again, air comes back within 2 s with the same scores, steps and data. Scorebug's own clock may come back up to 8 min 2 s behind.",
      `Why: Main switched to this standby at ${time(T0)}. The new standby was rebuilt from the show's record, and a graphic's own running clock can't be copied.`,
      'To make it exact: in a break, take Scorebug out and back in (OUT, then TAKE), then set the clock.',
    ]);
    expect(l.hover.small).toBe("Clocks built in noPlayout's editor are always exact.");
  });

  it('ready, inexact: one other timer, no bound', () => {
    const r = recovery({
      standby: {
        state: 'ready',
        eligibility: 'ready-inexact',
        launchFailures: 0,
        inexact: [{ instanceId: 'i-scorebug', timers: [message] }],
      },
    });
    const l = lightOf(channel(r), { ...ctx, onAir });
    expect(l.text).toBe('Standby ready · Scorebug timed message not exact');
    expect(l.hover.lines[0]).toContain("Scorebug's timed message may differ (it may show again, or be gone).");
    expect(l.hover.lines.join(' ')).not.toContain('behind');
  });

  it('ready, inexact: several, one line per timer and the fix once', () => {
    const r = recovery({
      standby: {
        state: 'ready',
        eligibility: 'ready-inexact',
        launchFailures: 0,
        inexact: [
          { instanceId: 'i-scorebug', timers: [clock] },
          { instanceId: 'i-ticker', timers: [tickerItem] },
        ],
      },
    });
    const l = lightOf(channel(r), { ...ctx, onAir });
    expect(l.text).toBe('Standby ready · 2 not exact');
    expect(l.hover.lines.filter((x) => x.startsWith("Scorebug's own clock"))).toHaveLength(1);
    expect(l.hover.lines.filter((x) => x.startsWith("Ticker's item may differ"))).toHaveLength(1);
    expect(l.hover.lines.filter((x) => x.startsWith('To make it exact'))).toHaveLength(1);
  });

  it('ready, inexact without GAP-H3 detail: generic text', () => {
    const r = recovery({ standby: { state: 'ready', eligibility: 'ready-inexact', launchFailures: 0 } });
    const l = lightOf(channel(r), { ...ctx, onAir });
    expect(l.tone).toBe('warn');
    expect(l.text).toBe('Standby ready · not exact');
  });

  it('rebuilding', () => {
    const r = recovery({
      standby: { state: 'rebuilding', eligibility: 'not-ready', launchFailures: 0 },
      lastFailover: { atUtcMs: T0, durationMs: 200, kind: 'warm', reason: '' },
    });
    const l = lightOf(channel(r), { ...ctx, onAir });
    expect(l).toMatchObject({ tone: 'warn', text: 'Standby rebuilding…', glyph: '▲' });
    expect(l.hover.lines[0]).toBe(
      `Main switched to its standby at ${time(T0)} and is building a new one. If air fails before it's ready, noPlayout rebuilds air from scratch; the output holds its last frame meanwhile.`,
    );
  });

  it('not ready (ready but not eligible) and failed', () => {
    const nr = lightOf(channel(recovery({ standby: { state: 'ready', eligibility: 'not-ready', launchFailures: 0 } })), {
      ...ctx,
      onAir,
    });
    expect(nr.text).toBe('Standby not ready · restarting it');
    expect(nr.hover.lines[0]).toBe("Main's spare renderer stopped responding, so noPlayout is restarting it.");
    const f = lightOf(channel(recovery({ standby: { state: 'failed', eligibility: 'not-ready', launchFailures: 3 } })), {
      ...ctx,
      onAir,
    });
    expect(f.tone).toBe('warn');
    expect(f.text).toBe("Standby not ready · couldn't start");
    expect(f.hover.lines[0]).toContain("Main's spare renderer couldn't start (3 tries).");
  });

  it('off: grey ring (D-033: unreachable in the product, tests only)', () => {
    const l = lightOf(channel(recovery({ standby: { state: 'off', eligibility: 'not-ready', launchFailures: 0 } })), {
      ...ctx,
      onAir,
    });
    expect(l).toMatchObject({ tone: 'off', text: 'Standby off', glyph: '○' });
  });

  it('no recovery block (engine before D2): no light at all', () => {
    expect(standbyLight(channel(undefined), { ...ctx, onAir })).toBeNull();
    expect(standbyLight(undefined, { ...ctx, onAir })).toBeNull();
  });
});

describe('program overlays and the strip line (GAP-H1/H2/H4)', () => {
  it("can't draw wins over restoring; absent fields show nothing", () => {
    expect(programOverlay(recovery({ cantDraw: true, restoring: true }))).toBe('cantDraw');
    expect(programOverlay(recovery({ restoring: true }))).toBe('restoring');
    expect(programOverlay(recovery())).toBeNull();
    expect(programOverlay(undefined)).toBeNull();
  });

  it('NDI output restarted: amber for 60 s, then nothing', () => {
    const ch = channel(recovery(), { output: { state: 'ok', pid: null, version: null, cef_version: null, chromium_version: null, paints: null, detail: null, lastRestart: { atUtcMs: T0, reason: 'a sender stopped responding' } } });
    expect(ndiRestartLine(ch, new Date(T0 + 59_000))).toBe(
      `▲ NDI output restarted at ${time(T0)}: a sender stopped responding. Receivers reconnect on their own.`,
    );
    expect(ndiRestartLine(ch, new Date(T0 + 60_000))).toBeNull();
    expect(ndiRestartLine(channel(recovery()), now)).toBeNull();
  });
});

describe('RecoveryWatcher: the toasts a health change makes (§2.9 "After a failover", §2.5)', () => {
  const warm = (over: Partial<RecoveryHealth> = {}) =>
    recovery({
      lastFailover: { atUtcMs: T0, durationMs: 200, kind: 'warm', reason: 'no heartbeat' },
      instances: [rec([clock]), rec([tickerItem], { instanceId: 'i-ticker', layer: 5 })],
      ...over,
    });
  const onAir = [entry(), entry({ label: '14 Ticker', takeId: 14, instanceId: 'i-ticker', layer: 5 })];
  const names = (id: string) => (id === '1' ? 'Main' : `Channel ${id}`);

  it('the first frame never toasts (a reload is not a failover); the next change toasts once', () => {
    const w = new RecoveryWatcher();
    expect(w.observe([channel(warm())], { names, onAir: () => onAir, now, actionName: ctx.actionName })).toEqual([]);
    expect(w.observe([channel(warm())], { names, onAir: () => onAir, now, actionName: ctx.actionName })).toEqual([]);
    const later = warm({ lastFailover: { atUtcMs: T0 + 60_000, durationMs: 300, kind: 'warm', reason: '' } });
    const toasts = w.observe([channel(later)], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    expect(toasts).toHaveLength(1);
    expect(toasts[0]).toMatchObject({
      tone: 'warn',
      ms: 8000,
      text: `Main switched to its standby at ${time(T0 + 60_000)} (0.3 s). Scores, steps and data are exact.`,
      lines: [
        '▲ Scorebug clock may be up to 8 min 2 s behind: set it now.',
        '▲ Ticker may show a different item.',
        'Details stay on the On-air strip · Health has the log',
      ],
    });
    expect(w.observe([channel(later)], { names, onAir: () => onAir, now, actionName: ctx.actionName })).toEqual([]);
  });

  it('with no exposed timer: "Everything is as it was."', () => {
    const w = new RecoveryWatcher();
    w.observe([channel(recovery())], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    const [t] = w.observe([channel(warm({ instances: [rec([])] }))], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    expect(t!.text).toBe(`Main switched to its standby at ${time(T0)} (0.2 s). Everything is as it was.`);
    expect(t!.lines).toEqual(['Details stay on the On-air strip · Health has the log']);
  });

  it('cold failure never claims a warm standby switch', () => {
    const w = new RecoveryWatcher();
    w.observe([channel(recovery())], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    expect(w.observe([channel(warm({ lastFailover: { atUtcMs: T0, durationMs: 1000, kind: 'cold', reason: '' } }))],
      { names, onAir: () => onAir, now, actionName: ctx.actionName })).toEqual([]);
  });

  it('cold path: "recovered at" toast when lastRecovered changes, with the per-timer notes', () => {
    const w = new RecoveryWatcher();
    w.observe([channel(recovery())], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    const cold = recovery({ lastRecovered: { atUtcMs: T0 + 2000 }, instances: [rec([clock])] });
    const [t] = w.observe([channel(cold)], { names, onAir: () => onAir, now, actionName: ctx.actionName });
    expect(t).toMatchObject({
      tone: 'ok',
      ms: 5000,
      text: `Main recovered at ${time(T0 + 2000)}. Graphics are back on their last step.`,
      lines: ['▲ Scorebug clock may be up to 8 min 2 s behind: set it now.'],
    });
  });
});
