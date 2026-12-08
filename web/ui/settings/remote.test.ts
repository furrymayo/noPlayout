// ADR 0134: Settings → Remote control and Hotkeys derivations: API address, the Fire by Take
// ID table from the routes table, port-in-use from Health's listener, RossTalk status line,
// token state and generation, Try it, hotkey capture rows, Take ID keys rows, log levels.
import { describe, expect, it } from 'vitest';
import type { RundownItem } from '../lib/types.ts';
import { ACTION_ROWS, captureChord, grabNote, logLevel, logOption, takeIdKeyRows, withBinding } from './hotkeys-edit.ts';
import {
  apiAddress,
  apiDocsUrl,
  fireRows,
  generateToken,
  parseTakeId,
  portInUse,
  rossTalkLine,
  scopeLabel,
  tokenIsSet,
  tokenStateLine,
  tryResult,
} from './remote.ts';
import { defaultSettings } from './fixtures.ts';

const item = (over: Partial<RundownItem> = {}): RundownItem => ({
  id: 'i1',
  takeId: 12,
  name: 'L3 · #11 Player Name',
  groupId: null,
  graphic: { id: 'g', versionHash: 'h' },
  data: {},
  target: { channelId: '1', layer: 3 },
  liveUpdate: true,
  mappings: [],
  pinnedActions: [],
  links: {}, hiddenActions: [],
  ...over,
});

describe('remote control', () => {
  it('API address uses the first LAN address, else loopback', () => {
    expect(apiAddress(['192.0.2.10', '10.0.0.5'], 8686)).toBe('http://192.0.2.10:8686/api');
    expect(apiAddress([], 8687)).toBe('http://127.0.0.1:8687/api');
    expect(apiDocsUrl('http://127.0.0.1:8686')).toBe('http://127.0.0.1:8686/api/docs');
  });
  it('Fire by Take ID rows come from the routes table', () => {
    const rows = fireRows('http://192.0.2.10:8686/api', 12);
    expect(rows.map((r) => [r.does, r.request])).toEqual([
      ['Cue 12 on Preview', 'POST /api/v1/takeid/12/cue'],
      ['Cue 12 and TAKE', 'POST /api/v1/takeid/12/take'],
      ['Next step of 12', 'POST /api/v1/takeid/12/next-step'],
      ['Take 12 off air', 'POST /api/v1/takeid/12/out'],
      ['TAKE / NEXT / OUT (whatever is cued)', 'POST /api/v1/rundown/take · /next-step · /out'],
    ]);
    expect(rows[0]!.copy).toBe('POST http://192.0.2.10:8686/api/v1/takeid/12/cue');
    expect(rows[4]!.copy.split('\n')).toHaveLength(3);
  });
  it('port in use reads the listener’s failed block and offers the suggested port', () => {
    expect(portInUse(null)).toBeNull();
    expect(portInUse({ state: 'starting' })).toBeNull();
    expect(portInUse({ state: 'listening', port: 8686, scope: 'anyone' })).toBeNull();
    expect(portInUse({ state: 'failed', port: 8686, scope: 'anyone', reason: 'Port 8686 is already used by another program.', suggestedPort: 8687 })).toEqual({
      port: 8686,
      reason: 'Port 8686 is already used by another program.',
      suggested: 8687,
    });
    expect(portInUse({ state: 'failed', port: 8686, scope: 'lan', reason: 'r' })!.suggested).toBe(8687);
  });
  it('RossTalk status line', () => {
    expect(rossTalkLine(undefined)).toBeNull();
    expect(rossTalkLine({ enabled: false, port: 7788, state: 'off', tcpClients: 0, unknownCount: 0 })).toEqual({ text: 'Off', tone: 'off', suggested: null });
    expect(rossTalkLine({ enabled: true, port: 7788, state: 'listening', tcpClients: 1, unknownCount: 0 })!.text).toBe('Listening on port 7788 · 1 controller connected');
    expect(rossTalkLine({ enabled: true, port: 7788, state: 'failed', reason: 'Port 7788 is already used by another program.', tcpClients: 0, unknownCount: 0 })).toEqual({
      text: 'Not listening: Port 7788 is already used by another program.',
      tone: 'error',
      suggested: 7789,
    });
  });
  it('token state for a string, null and a LAN {set} read; generated tokens pass the rule', () => {
    expect(tokenIsSet(null)).toBe(false);
    expect(tokenIsSet('abcdefghijklmnop')).toBe(true);
    expect(tokenIsSet({ set: true })).toBe(true);
    expect(tokenIsSet({ set: false })).toBe(false);
    expect(tokenStateLine(null)).toBe('No token: anyone allowed by Who can connect can control noPlayout.');
    expect(tokenStateLine('abcdefghijklmnop')).toBe('A token is set: controllers must send it.');
    const t = generateToken((b) => b.map((_, i) => (i * 37) % 256));
    expect(t).toMatch(/^[A-Za-z0-9]{32}$/);
    expect(generateToken()).toMatch(/^[A-Za-z0-9]{32}$/);
  });
  it('scope labels and Take ID parsing', () => {
    expect(['anyone', 'lan', 'localhost'].map((s) => scopeLabel(s as never))).toEqual(['Anyone on the network', 'Local network only', 'This computer only']);
    expect(parseTakeId('12')).toBe(12);
    expect(parseTakeId(' 9999 ')).toBe(9999);
    expect(parseTakeId('0')).toBeNull();
    expect(parseTakeId('10000')).toBeNull();
    expect(parseTakeId('abc')).toBeNull();
  });
  it('Try it result names the item and its target', () => {
    expect(tryResult(item(), 'Main')).toBe('12 L3 · #11 Player Name → Main · Layer 3');
  });
});

describe('hotkeys edit', () => {
  it('the table has one row per engine action with the typing-safe alternates', () => {
    expect(ACTION_ROWS.map((r) => [r.action, r.typing])).toEqual([
      ['take', 'Ctrl+Space'],
      ['takeAndAdvance', '—'],
      ['nextStep', 'Ctrl+Shift+Space'],
      ['out', 'Esc, Esc (first leaves the field)'],
      ['clearAll', 'Esc, ⇧Esc'],
      ['selectPrevious', '—'],
      ['selectNext', '—'],
      ['sendPending', 'same'],
    ]);
  });
  it('captures a chord from a keydown; a bare modifier keeps waiting', () => {
    expect(captureChord({ code: 'ShiftLeft', ctrlKey: false, shiftKey: true, altKey: false, metaKey: false })).toBeNull();
    expect(captureChord({ code: 'Escape', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false })).toBe('Escape');
    expect(captureChord({ code: 'KeyT', ctrlKey: true, shiftKey: true, altKey: false, metaKey: false })).toBe('Ctrl+Shift+KeyT');
    const b = withBinding(defaultSettings().hotkeys.bindings, 'take', 'KeyT');
    expect(b.take).toEqual(['KeyT']);
    expect(b.out).toEqual(['Escape']);
  });
  it('the OS-grab note by platform', () => {
    expect(grabNote('MacIntel')).toMatch(/^macOS uses Ctrl\+Space/);
    expect(grabNote('Linux x86_64')).toMatch(/^Some Linux input methods/);
    expect(grabNote('Win32')).toBeNull();
  });
  it('Take ID keys rows join the show’s items; a missing number reads "no item"', () => {
    const rows = takeIdKeyRows(
      [
        { key: 'F1', takeId: 12, action: 'cue' },
        { key: 'F3', takeId: 47, action: 'cueAndTake' },
      ],
      [item()],
    );
    expect(rows).toEqual([
      { key: 'F1', display: 'F1', takeId: 12, item: '12 · L3 · #11 Player Name', action: 'cue' },
      { key: 'F3', display: 'F3', takeId: 47, item: null, action: 'cueAndTake' },
    ]);
  });
  it('log level options map both ways', () => {
    expect(['info', 'debug', 'trace', 'warn', 'off'].map(logOption)).toEqual(['normal', 'detailed', 'everything', 'normal', 'normal']);
    expect((['normal', 'detailed', 'everything'] as const).map(logLevel)).toEqual(['info', 'debug', 'trace']);
  });
});
