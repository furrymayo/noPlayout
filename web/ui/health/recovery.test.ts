// ADR 0134: Health's Recovery block and tiles as a table: durations ("8 min 2 s"), the standby
// header per state, every copy-cell fidelity, the restore estimate, page lag, the amber
// notes, metric tiles with and without the GAP-H1/H6 fields, the session event ring.
import { describe, expect, it } from 'vitest';
import type { CopyRecord, HealthView, RecoveryHealth, StandbyHealth } from '../lib/types.ts';
import { channelHealth, cleanStatus, onAirEntry } from '../settings/fixtures.ts';
import { RING_SIZE, eventsToShow, observe, pushEvents } from './events.ts';
import {
  copyCell,
  count,
  duration,
  metricTiles,
  pageLagLine,
  recoveryNotes,
  recoveryRows,
  restoreCell,
  seconds,
  standbyLine,
} from './recovery.ts';

const t = (utcMs: number) => `T${utcMs}`;

const standby = (over: Partial<StandbyHealth> = {}): StandbyHealth => ({ state: 'ready', eligibility: 'exact', launchFailures: 0, ...over });

const recovery = (over: Partial<RecoveryHealth> = {}): RecoveryHealth => ({
  standby: standby(),
  instances: [{ instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 1284 }],
  pages: [],
  ...over,
});

describe('numbers', () => {
  it.each([
    [482_000, '8 min 2 s'],
    [42_000, '42 s'],
    [0, '0 s'],
    [1_172_000, '19 min 32 s'],
    [3_661_000, '61 min 1 s'],
  ])('duration(%i) = %s', (ms, text) => {
    expect(duration(ms)).toBe(text);
  });
  it('seconds and counts', () => {
    expect(seconds(200)).toBe('0.2');
    expect(seconds(385)).toBe('0.4');
    expect(seconds(9_000)).toBe('9');
    expect(seconds(15_693)).toBe('16');
    expect(count(1284)).toBe('1,284');
    expect(restoreCell(1284)).toBe('1,284 actions · ≈ 0.4 s');
  });
});

describe('standby line', () => {
  it.each([
    ['exact', standby(), 'ok', 'Standby ready'],
    ['off', standby({ state: 'off' }), 'off', 'Standby off'],
    ['failed', standby({ state: 'failed', eligibility: 'not-ready', launchFailures: 3 }), 'warn', "Standby not ready · couldn't start"],
    ['rebuilding', standby({ state: 'rebuilding', eligibility: 'not-ready' }), 'warn', 'Standby rebuilding…'],
    ['ready-inexact without detail', standby({ eligibility: 'ready-inexact' }), 'warn', 'Standby ready · not exact'],
    [
      'one clock',
      standby({ eligibility: 'ready-inexact', inexact: [{ instanceId: 'i-scorebug', timers: [{ label: 'clock', kind: 'clock', behindMs: 1_172_000, declared: true }] }] }),
      'warn',
      'Standby ready · Scorebug clock not exact (up to 19 min 32 s)',
    ],
    [
      'one timer',
      standby({ eligibility: 'ready-inexact', inexact: [{ instanceId: 'i-scorebug', timers: [{ label: 'timed message', kind: 'timer', declared: true }] }] }),
      'warn',
      'Standby ready · Scorebug timed message not exact',
    ],
    [
      'several',
      standby({
        eligibility: 'ready-inexact',
        inexact: [
          { instanceId: 'i-scorebug', timers: [{ label: 'clock', kind: 'clock', behindMs: 482_000, declared: true }] },
          { instanceId: 'i-ticker', timers: [{ label: 'item', kind: 'timer', declared: true }] },
        ],
      }),
      'warn',
      'Standby ready · 2 not exact',
    ],
  ])('%s', (_name, s, tone, text) => {
    const line = standbyLine(s, (id) => (id === 'i-scorebug' ? 'Scorebug' : id === 'i-ticker' ? 'Ticker' : null));
    expect(line).toMatchObject({ tone, text });
  });
  it('several lists one line per timer; absent block → null', () => {
    const line = standbyLine(
      standby({
        eligibility: 'ready-inexact',
        inexact: [
          { instanceId: 'a', timers: [{ label: 'clock', kind: 'clock', behindMs: 482_000, declared: true }] },
          { instanceId: 'b', timers: [{ label: 'item', kind: 'timer', declared: true }] },
        ],
      }),
      (id) => (id === 'a' ? 'Scorebug' : 'Ticker'),
    );
    expect(line!.lines).toEqual(['Scorebug clock up to 8 min 2 s behind', 'Ticker item may differ']);
    expect(standbyLine(undefined, () => null)).toBeNull();
  });
});

describe('copy cells', () => {
  const copy = (over: Partial<CopyRecord>): CopyRecord => ({ fidelity: 'live', timers: [], ...over });
  it.each([
    ['live', copy({}), 'Live', false],
    ['checkpoint', copy({ fidelity: 'checkpointExact' }), 'From checkpoint · exact', false],
    ['replayed exact', copy({ fidelity: 'replayed', rebuiltAtUtcMs: 1 }), 'Rebuilt T1 · exact', false],
    ['clock', copy({ fidelity: 'replayedTimed', rebuiltAtUtcMs: 1, timers: [{ label: 'clock', kind: 'clock', behindMs: 482_000, declared: true }] }), 'Rebuilt T1 · clock up to 8 min 2 s behind', true],
    ['timed message', copy({ fidelity: 'replayedTimed', rebuiltAtUtcMs: 1, timers: [{ label: 'timed message', kind: 'timer', declared: true }] }), 'Rebuilt T1 · timed message may differ', true],
    ['ticker item', copy({ fidelity: 'replayedTimed', rebuiltAtUtcMs: 1, timers: [{ label: 'item', kind: 'timer', declared: true }] }), 'Rebuilt T1 · item may differ', true],
    ['several', copy({ fidelity: 'replayedTimed', rebuiltAtUtcMs: 1, timers: [{ label: 'clock', kind: 'clock', behindMs: 1000, declared: true }, { label: 'item', kind: 'timer', declared: true }] }), 'Rebuilt T1 · 2 not exact', true],
    ['undeclared', copy({ fidelity: 'replayedTimed', rebuiltAtUtcMs: 1, timers: [{ label: '', kind: 'timer', declared: false }] }), 'Rebuilt T1 · may differ (own timing)', true],
  ])('%s', (_name, c, text, amber) => {
    expect(copyCell(c, t)).toMatchObject({ text, amber });
  });
  it('absent → null (nothing rendered until GAP-H3)', () => {
    expect(copyCell(undefined)).toBeNull();
  });
});

describe('rows, lag and notes', () => {
  it('one row per on-air instance labelled from the strip; cued copies are skipped', () => {
    const rec = recovery({
      instances: [
        { instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 1284, copyOnAir: { fidelity: 'live', timers: [] } },
        { instanceId: 'i-cued', generation: 1, layer: 3, cued: true, journalLen: 2 },
        { instanceId: 'i-api', generation: 1, layer: 5, cued: false, journalLen: 52_310 },
      ],
    });
    const rows = recoveryRows(rec, [onAirEntry()], t);
    expect(rows.map((r) => [r.label, r.restore, r.copyOnAir?.text ?? null, r.amber])).toEqual([
      ['10 Scorebug', '1,284 actions · ≈ 0.4 s', 'Live', false],
      ['Layer 5', '52,310 actions · ≈ 16 s', null, false],
    ]);
    expect(recoveryRows(undefined, [])).toEqual([]);
  });
  it('page lag in program · standby · preview order, only pages with a lag', () => {
    expect(pageLagLine([
      { page: 'preview', sinceLastMs: 1, lagMs: 6.2, behindSeq: 0 },
      { page: 'program-standby', sinceLastMs: 1, lagMs: 4, behindSeq: 0 },
      { page: 'program-active', sinceLastMs: 1, lagMs: 3, behindSeq: 0 },
    ])).toBe('Page lag: program 3 ms · standby 4 ms · preview 6 ms');
    expect(pageLagLine([{ page: 'program-active', sinceLastMs: 1, behindSeq: 0 }])).toBeNull();
    expect(pageLagLine([])).toBeNull();
  });
  it('notes: long journal (engine text first), checkpoint discarded/overdue, quarantined action', () => {
    const rec = recovery({
      instances: [
        { instanceId: 'i-ticker', generation: 1, layer: 5, cued: false, journalLen: 52_310 },
        { instanceId: 'i-clock', generation: 1, layer: 2, cued: false, journalLen: 10, checkpoint: { discardedAtUtcMs: 5, overdueMs: 45_000 }, quarantined: { actionId: 'Show message', atUtcMs: 6 } },
      ],
    });
    const rows = recoveryRows(rec, [onAirEntry({ instanceId: 'i-ticker', label: '14 Ticker', graphicName: 'Ticker', layer: 5 }), onAirEntry({ instanceId: 'i-clock', label: '24 Game clock', graphicName: 'Game clock', layer: 2 })], t);
    expect(recoveryNotes(rec, rows, new Map(), t)).toEqual([
      '▲ Restoring Ticker after a crash would take about 16 s (52,310 actions kept). Nothing is dropped; re-taking Ticker in a break resets this.',
      '▲ Game clock · Designed: 1 checkpoint discarded at T5 and restored from its start instead; air not affected. This is a bug in the graphic or in noPlayout: please send Copy diagnostics.',
      "▲ Game clock · Designed: no checkpoint for 45 s (it's busy); restore would replay more.",
      '▲ "Show message" froze this graphic and was skipped. Both copies froze while running Show message, so noPlayout brought Game clock back without it. Check the graphic before using that action again.',
    ]);
    expect(recoveryNotes(rec, rows, new Map([['i-ticker', 'Restoring Ticker would take about 9 s.']]), t)[0]).toBe('▲ Restoring Ticker would take about 9 s.');
  });
});

describe('metric tiles', () => {
  it('the three M2 tiles always; GAP-H1/H6 tiles only when their fields exist', () => {
    const ch = channelHealth();
    expect(metricTiles(ch).map((x) => [x.key, x.value, x.sub, x.amber])).toEqual([
      ['frameRate', '59.94', 'of 59.94', false],
      ['dropped', '0', 'since reset', false],
      ['duplicated', '0', 'since reset', false],
    ]);
    const full = channelHealth({
      frames: { ...ch.frames, dropped: 3, duplicated: 2, last_drop_utc_ms: 7 },
      renderer: { state: 'ok', pid: 1, version: null, cef_version: null, chromium_version: null, paints: null, detail: null, paintMs: { avg: 6.1, budget: 16.7 } },
      memoryMb: 412.4,
      recovery: recovery({ restarts: 1, failovers: 2, lastFailover: { atUtcMs: 9, durationMs: 200, kind: 'warm', reason: 'renderer stopped responding' } }),
    });
    expect(metricTiles(full, { dropped: 0, duplicated: 0 }, t).map((x) => [x.key, x.value, x.sub, x.amber])).toEqual([
      ['frameRate', '59.94', 'of 59.94', false],
      ['dropped', '3', 'last T7', true],
      ['duplicated', '2', 'since reset', false],
      ['renderTime', '6.1 ms', 'avg of 16.7 ms', false],
      ['memory', '412 MB', 'renderer', false],
      ['restarts', '1', 'since reset', false],
      ['failovers', '2', 'last T9', true],
    ]);
  });
  it('Reset counters subtracts the baseline', () => {
    const ch = channelHealth({ frames: { ...channelHealth().frames, dropped: 5, duplicated: 4, last_drop_utc_ms: 7 } });
    const tiles = metricTiles(ch, { dropped: 5, duplicated: 1 }, t);
    expect(tiles[1]).toMatchObject({ value: '0', sub: 'since reset', amber: false });
    expect(tiles[2]).toMatchObject({ value: '3' });
  });
});

describe('session event ring', () => {
  const base: HealthView = {
    engine: { state: 'running', version: '0.1.0', pid: 1, uptime_ms: 1000 },
    renderer: { state: 'ok', pid: 2, version: null, cef_version: null, chromium_version: null, paints: null, detail: null },
    output: { state: 'ok', pid: 3, version: null, cef_version: null, chromium_version: null, paints: null, detail: null },
    channels: [channelHealth({ recovery: recovery() })],
    playout: { autosave: { state: 'saved' }, restoreOfferPending: false, instances: [], unknownTakeIds: [] },
  };
  const obs = (health: HealthView | null, rev: number | null = 1, status = cleanStatus()) => ({ health, settingsRev: rev, settingsStatus: status });
  const name = (id: string) => (id === '1' ? 'Main' : id);

  it('a settings rev bump → "Settings applied"; the same rev → nothing', () => {
    expect(observe(obs(base, 1), obs(base, 2), 100, name)).toEqual([{ atUtcMs: 100, tone: 'ok', text: 'Settings applied' }]);
    expect(observe(obs(base, 2), obs(base, 2), 100, name)).toEqual([]);
    expect(observe(obs(null, null), obs(base, 1), 100, name)).toEqual([]);
  });
  it('new unknown Take IDs, a failed listener, runtime found, RossTalk state', () => {
    const next: HealthView = {
      ...base,
      playout: { ...base.playout!, unknownTakeIds: [{ takeId: 47, atUtcMs: 50 }] },
      listener: { state: 'failed', port: 8686, scope: 'anyone', reason: 'Port 8686 is already used by another program.' },
      ndi: { runtime: { state: 'ok', version: '6', searched: [], detail: null, install_url: null } },
      rosstalk: { enabled: true, port: 7788, state: 'listening', tcpClients: 0, unknownCount: 0 },
    };
    const prev: HealthView = { ...base, ndi: { runtime: { state: 'missing', version: null, searched: [], detail: null, install_url: null } } };
    expect(observe(obs(prev), obs(next), 100, name).map((e) => e.text)).toEqual([
      'Remote: Take ID 47 not found (nothing taken)',
      "API listener couldn't start: Port 8686 is already used by another program.",
      'NDI Runtime found (Check again); outputs starting',
      'RossTalk listener on, port 7788',
    ]);
    // Nothing repeats on the next unchanged frame.
    expect(observe(obs(next), obs(next), 101, name)).toEqual([]);
  });
  it('failover, restart, standby change, output recycle, can’t draw', () => {
    const prev: HealthView = { ...base, channels: [channelHealth({ recovery: recovery({ restarts: 0 }) })] };
    const next: HealthView = {
      ...base,
      channels: [
        channelHealth({
          recovery: recovery({
            restarts: 1,
            lastRecovered: { atUtcMs: 60 },
            lastFailover: { atUtcMs: 55, durationMs: 200, kind: 'warm', reason: 'renderer stopped responding' },
            standby: standby({ state: 'rebuilding', eligibility: 'not-ready' }),
            cantDraw: true,
            tries: 3,
          }),
          output: { ...base.output, lastRestart: { atUtcMs: 58, reason: 'a sender stopped responding' } },
        }),
      ],
    };
    expect(observe(obs(prev), obs(next), 100, name).map((e) => e.text)).toEqual([
      'Main switched to standby in 0.2 s: renderer stopped responding',
      'Main renderer restarted; graphics restored',
      'NDI output restarted: a sender stopped responding',
      "Main: renderer can't draw (3 tries)",
    ]);
    const ready: HealthView = { ...next, channels: [channelHealth({ recovery: recovery({ standby: standby({ eligibility: 'ready-inexact', inexact: [{ instanceId: 'i', timers: [{ label: 'clock', kind: 'clock', behindMs: 482_000, declared: true }] }] }) }) })] };
    expect(observe(obs(next), obs(ready), 100, name).map((e) => e.text)).toEqual(['Main standby ready, not exact: clock up to 8 min 2 s behind']);
  });
  it('the ring keeps the newest 50, newest first; the engine ring wins when present', () => {
    let ring = pushEvents([], [{ atUtcMs: 1, tone: 'ok', text: 'a' }, { atUtcMs: 2, tone: 'ok', text: 'b' }]);
    expect(ring.map((e) => e.text)).toEqual(['b', 'a']);
    for (let i = 0; i < 60; i++) ring = pushEvents(ring, [{ atUtcMs: 10 + i, tone: 'ok', text: `e${i}` }]);
    expect(ring).toHaveLength(RING_SIZE);
    expect(ring[0]!.text).toBe('e59');
    expect(eventsToShow(null, ring)).toEqual(ring);
    expect(eventsToShow({ ...base, events: [{ atUtcMs: 1, tone: 'ok', text: 'old' }, { atUtcMs: 2, tone: 'warn', text: 'new' }] }, ring).map((e) => e.text)).toEqual(['new', 'old']);
  });
});
