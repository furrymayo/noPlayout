// ADR 0134: the settings diff and the UI.md §4.1 outcome table: 200 with/without warnings,
// 409 stale (+ newer version), 422 field paths, 428 restart confirm (D-054: never a removal
// confirm), 503 rows 1/2/3/8 by the GAP-E9 field and by the store's fallback labels,
// engine-down kinds; reload-and-keep re-bases the draft's changes onto a fresh document.
import { describe, expect, it } from 'vitest';
import { ApiError, problemFromResponse } from '../lib/api.ts';
import { ACTION_LABELS, bindingConflict, validateSettings } from './validate.ts';
import {
  appliedOutcome,
  appliedToasts,
  changedPaths,
  confirmSpec,
  countChanges,
  outcomeFor,
  rebaseDraft,
  runningNowLine,
} from './draft.ts';
import { defaultSettings, twoChannels } from './fixtures.ts';

const headers = { get: () => null };
const problem = (status: number, body: Record<string, unknown>): ApiError =>
  problemFromResponse('settingsPut', status, headers, { type: 'about:blank', title: 'Check your settings', status, ...body });

describe('diff', () => {
  it('counts changed leaves; an added channel is one change', () => {
    const base = defaultSettings();
    const draft = defaultSettings();
    expect(countChanges(base, draft)).toBe(0);
    draft.ui.clock24h = false;
    draft.server.port = 8687;
    draft.channels[0]!.ndi.mode = 'separate';
    expect(changedPaths(base, draft)).toEqual(['/server/port', '/channels/0/ndi/mode', '/ui/clock24h']);
    expect(countChanges(base, twoChannels())).toBe(1);
    expect(changedPaths(base, twoChannels())).toEqual(['/channels/1']);
    expect(countChanges(null, draft)).toBe(0);
  });
  it('compares hotkey chord arrays whole', () => {
    const base = defaultSettings();
    const draft = defaultSettings();
    draft.hotkeys.bindings.take = ['KeyT'];
    expect(changedPaths(base, draft)).toEqual(['/hotkeys/bindings/take']);
  });
  it('rebases the draft’s changes onto a fresh document by channel id', () => {
    const base = twoChannels();
    const draft = twoChannels();
    draft.ui.clock24h = false;
    draft.channels[1]!.ndi.mode = 'fillAlpha';
    draft.channels.push({ ...twoChannels().channels[1]!, id: '3', name: 'Backstage' });
    const fresh = twoChannels();
    fresh.server.port = 9000; // changed elsewhere
    fresh.channels[1]!.name = 'Board'; // renamed elsewhere
    const out = rebaseDraft(fresh, base, draft);
    expect(out.server.port).toBe(9000);
    expect(out.ui.clock24h).toBe(false);
    expect(out.channels.map((c) => c.id)).toEqual(['1', '2', '3']);
    expect(out.channels[1]).toMatchObject({ name: 'Board', ndi: { mode: 'fillAlpha' } });
    expect(out.channels[2]!.name).toBe('Backstage');
  });
  it('rebase drops a channel the draft removed and skips one the fresh document lost', () => {
    const base = twoChannels();
    const draft = defaultSettings(); // removed channel 2
    const fresh = twoChannels();
    expect(rebaseDraft(fresh, base, draft).channels.map((c) => c.id)).toEqual(['1']);
    const draft2 = twoChannels();
    draft2.channels[1]!.layers = 20;
    expect(rebaseDraft(defaultSettings(), base, draft2).channels.map((c) => c.id)).toEqual(['1']);
  });
});

describe('outcomes', () => {
  it('200: applied; warnings become amber toasts, none → "Settings applied"', () => {
    const ok = appliedOutcome({ rev: 4, warnings: [] });
    expect(ok).toEqual({ kind: 'applied', rev: 4, warnings: [] });
    expect(appliedToasts([])).toEqual([{ text: 'Settings applied', tone: 'ok' }]);
    const warned = appliedOutcome({ rev: 5, warnings: [{ kind: 'lastGood', message: 'Settings applied. The backup copy (last good settings) couldn’t be updated; noPlayout tries again next time.' }] });
    expect(appliedToasts(warned.kind === 'applied' ? warned.warnings : [])).toEqual([{ text: expect.stringContaining('backup copy'), tone: 'warn' }]);
  });
  it('422: field errors by JSON pointer', () => {
    const o = outcomeFor(problem(422, { detail: 'Check your settings.', errors: [{ path: '/channels/1/ndi/sourceName', message: 'Another channel already uses this name.' }] }));
    expect(o).toMatchObject({ kind: 'fields', errors: [{ path: '/channels/1/ndi/sourceName' }] });
  });
  it('409: stale with the engine’s sentence; newer version held flagged', () => {
    const stale = outcomeFor(problem(409, { detail: 'These settings were changed somewhere else while you edited (another window or remote control).' }));
    expect(stale).toEqual({ kind: 'stale', message: expect.stringContaining('changed somewhere else'), newerVersionHeld: false });
    const newer = outcomeFor(problem(409, { detail: 'These settings were written by a newer noPlayout.', newerVersionHeld: true }));
    expect(newer).toMatchObject({ kind: 'stale', newerVersionHeld: true });
  });
  it('428 with restartNeeded: confirm names the channel and the unaffected ones', () => {
    const o = outcomeFor(problem(428, { detail: 'Applying restarts the renderer…', restartNeeded: [{ channel: '1', name: 'Main', onAir: 2 }] }));
    expect(o).toMatchObject({ kind: 'confirm', affected: [{ channel: '1', name: 'Main', onAir: 2 }] });
    const spec = confirmSpec(o.kind === 'confirm' ? o.affected : [], twoChannels().channels, (id) => id);
    expect(spec.title).toBe('Apply and restart Main?');
    expect(spec.body).toEqual([
      "Main has 2 graphics on air. Applying restarts Main's renderer: its outputs go blank briefly, then the graphics come back on their current step.",
      'Video Board is not affected.',
    ]);
    expect(spec.button).toBe('Apply and restart Main');
    expect(confirmSpec([{ channel: '1', name: 'Main', onAir: 1 }], defaultSettings().channels, (id) => id).body).toEqual([
      expect.stringContaining('Main has 1 graphic on air.'),
    ]);
  });
  it('a multi-channel restart names every affected channel, not only the first', () => {
    const spec = confirmSpec([{ channel: '1', name: 'Main', onAir: 2 }, { channel: '2', name: 'Video Board', onAir: 1 }], twoChannels().channels, (id) => id);
    expect(spec.title).toBe('Apply and restart Main and Video Board?');
    expect(spec.body).toHaveLength(2);
    expect(spec.body[0]).toContain('Main has 2 graphics on air');
    expect(spec.body[1]).toContain('Video Board has 1 graphic on air');
    expect(spec.body.join(' ')).not.toContain('not affected');
  });
  it('428 without restartNeeded (If-Match missing) is a plain failure', () => {
    expect(outcomeFor(problem(428, { detail: 'Read the settings before applying changes.' }))).toMatchObject({ kind: 'failed', row: 1 });
  });
  it.each([
    ['stepFailed', { outcome: 'stepFailed', step: 'Video Board, starting the NDI sender' }, 1],
    ['pendingWriteFailed', { outcome: 'pendingWriteFailed' }, 2],
    ['saveFailedUndone', { outcome: 'saveFailedUndone' }, 3],
    ['degraded', { outcome: 'degraded', degraded: [{ step: 'x', error: 'e', undoError: 'u' }] }, 8],
    ['fallback: step label pending', { step: 'saving pending settings' }, 2],
    ['fallback: step label save', { step: 'saving settings' }, 3],
    ['fallback: degraded[]', { step: 'channel 2', degraded: [{ step: 'x', error: 'e', undoError: 'u' }] }, 8],
    ['fallback: any other step', { step: 'channel 2, starting the NDI sender' }, 1],
  ])('503 %s → row %i', (_name, extra, row) => {
    const o = outcomeFor(problem(503, { detail: 'Couldn’t apply.', ...extra }));
    expect(o).toMatchObject({ kind: 'failed', row, message: 'Couldn’t apply.' });
  });
  it('engine-down kinds carry the client’s own words', () => {
    const e = new ApiError({ route: 'settingsPut', status: 0, title: 'noPlayout has stopped. Restart it to continue.', kind: 'stopped' });
    expect(outcomeFor(e)).toEqual({ kind: 'engine', message: 'noPlayout has stopped. Restart it to continue.' });
  });
  it('row 8 list: "Running now: Main as saved · Video Board with no NDI output"', () => {
    expect(runningNowLine([{ resource: 'Main', asSaved: true }, { resource: 'Video Board', asSaved: false, note: 'Video Board with no NDI output' }])).toBe(
      'Running now: Main as saved · Video Board with no NDI output',
    );
    expect(runningNowLine(undefined)).toBeNull();
    expect(runningNowLine([])).toBeNull();
  });
});

describe('validate', () => {
  it('the default document is valid', () => {
    expect(validateSettings(defaultSettings())).toEqual([]);
    expect(validateSettings(twoChannels())).toEqual([]);
  });
  it.each([
    ['port below 1024', (d: ReturnType<typeof defaultSettings>) => void (d.server.port = 80), '/server/port', 'Choose a port from 1024 to 65535.'],
    ['rosstalk port above range', (d: ReturnType<typeof defaultSettings>) => void (d.rosstalk.port = 70000), '/rosstalk/port', 'Choose a port from 1024 to 65535.'],
    ['rosstalk on the API port', (d: ReturnType<typeof defaultSettings>) => void ((d.rosstalk.enabled = true), (d.rosstalk.port = 8686)), '/rosstalk/port', 'Choose another port.'],
    ['short token', (d: ReturnType<typeof defaultSettings>) => void (d.server.accessToken = 'short'), '/server/accessToken', 'Use 16–128 letters, numbers, underscores or dashes.'],
    ['zero scale', (d: ReturnType<typeof defaultSettings>) => void (d.ui.uiScale = 0), '/ui/uiScale', 'Choose a scale greater than zero.'],
    ['layers out of range', (d: ReturnType<typeof defaultSettings>) => void (d.channels[0]!.layers = 999), '/channels/0/layers', 'Choose 1–998 layers.'],
    ['empty source name', (d: ReturnType<typeof defaultSettings>) => void (d.channels[0]!.ndi.sourceName = ' '), '/channels/0/ndi/sourceName', 'Enter a name.'],
    ['hotkey already another action', (d: ReturnType<typeof defaultSettings>) => void (d.hotkeys.bindings.take = ['ArrowRight']), '/hotkeys/bindings/take', '→ is already NEXT STEP'],
    ['hotkey is a Take ID key', (d: ReturnType<typeof defaultSettings>) => void (d.hotkeys.bindings.out = ['Digit7']), '/hotkeys/bindings/out', 'This key is used for Take ID entry.'],
    ['hotkey is a fixed alternate', (d: ReturnType<typeof defaultSettings>) => void (d.hotkeys.bindings.out = ['Ctrl+Space']), '/hotkeys/bindings/out', 'Ctrl+Space is already TAKE'],
  ])('%s', (_name, change, path, message) => {
    const doc = defaultSettings();
    change(doc);
    expect(validateSettings(doc)).toContainEqual({ path, message });
  });
  it('a conflict names the existing action in product order; a free key has none', () => {
    const b = defaultSettings().hotkeys.bindings;
    expect(bindingConflict('Shift+Escape', 'take', b)).toBe('Shift+Esc is already CLEAR ALL');
    expect(bindingConflict('KeyT', 'take', b)).toBeNull();
    expect(bindingConflict('Space', 'take', b)).toBeNull();
    expect(bindingConflict('NumpadEnter', 'take', b)).toBe('This key is used for Take ID entry.');
    expect(ACTION_LABELS.map(([a]) => a)).toEqual(['take', 'takeAndAdvance', 'nextStep', 'out', 'clearAll', 'selectPrevious', 'selectNext', 'sendPending']);
  });
});
