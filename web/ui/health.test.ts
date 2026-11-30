import { describe, expect, it } from 'vitest';
import {
  type ChannelHealth,
  type ChildHealth,
  type EngineStatus,
  type Health,
  type SenderHealth,
  channelLight,
  channelSummary,
  channelTitle,
  channels,
  clockTime,
  droppedIsAmber,
  fps,
  framesLine,
  installUrl,
  programHeader,
  rendererLine,
  runtimeMissing,
  senderLabel,
  senderLight,
  senderStatus,
  statusLine,
} from './health.ts';

const child = (over: Partial<ChildHealth> = {}): ChildHealth => ({
  state: 'starting',
  pid: null,
  version: null,
  cef_version: null,
  chromium_version: null,
  paints: null,
  detail: null,
  ...over,
});

const health = (over: Partial<Health> = {}): Health => ({
  engine: { state: 'running', version: '0.0.1', pid: 1, uptime_ms: 10 },
  renderer: child({ state: 'ok' }),
  output: child({ state: 'ok' }),
  ...over,
});

const status = (renderer: ChildHealth): EngineStatus => ({
  mode: 'spawned',
  port: 8686,
  error: null,
  health: health({ renderer }),
});

const sender = (over: Partial<SenderHealth> = {}): SenderHealth => ({
  name: 'NOPLAYOUT Main',
  kind: 'fill_alpha',
  state: 'sending',
  receivers: 2,
  detail: null,
  ...over,
});

const channel = (over: Partial<ChannelHealth> = {}, senders: SenderHealth[] = [sender()]): ChannelHealth => ({
  id: '1',
  name: 'Main',
  format: { width: 1920, height: 1080, rate_num: 60000, rate_den: 1001, label: '1080p59.94' },
  frames: {
    rate_fps: 59.94,
    nominal_fps: 59.94,
    dropped: 0,
    duplicated: 2,
    last_drop_utc_ms: null,
    submit_blocked: 0,
    pair_partial: 0,
  },
  ndi: { enabled: true, layout: 'fill_alpha', fill_type: 'unshaped', senders },
  test_pattern: false,
  ...over,
});

describe('statusLine', () => {
  it('shows the M0 line when the renderer is up', () => {
    const s = status(child({ state: 'ok', cef_version: '156.0.31' }));
    expect(statusLine(s)).toBe('Engine: running · Renderer: CEF 156.0.31 OK');
  });

  it('shows renderer progress and failure in plain words', () => {
    expect(rendererLine(child())).toBe('Renderer: starting');
    expect(rendererLine(child({ state: 'missing' }))).toBe('Renderer: not found');
    expect(rendererLine(child({ state: 'failed' }))).toBe('Renderer: failed');
  });

  it('covers an engine that is not answering', () => {
    expect(statusLine({ mode: 'none', port: 8686, health: null, error: 'x' })).toBe(
      'Engine: not running',
    );
    expect(statusLine({ mode: 'spawned', port: 8686, health: null, error: null })).toBe(
      'Engine: starting',
    );
  });
});

describe('Health channel block (UI.md §6)', () => {
  it('summary line and light: all sending', () => {
    expect(channelSummary(channel())).toEqual({ light: 'green', text: 'All outputs sending' });
    expect(channelLight(channel())).toBe('green');
    expect(channelTitle(channel())).toBe('Main · 1080p59.94');
  });

  it('summary line: one output has an error, worst light wins', () => {
    const ch = channel({}, [
      sender({ name: 'NOPLAYOUT Main FILL', kind: 'fill', state: 'error', detail: 'NDI Runtime not installed', receivers: 0 }),
      sender({ name: 'NOPLAYOUT Main KEY', kind: 'key', state: 'sending' }),
    ]);
    expect(channelSummary(ch)).toEqual({ light: 'red', text: '1 output has an error' });
    expect(channelLight(ch)).toBe('red');
    const both = channel({}, [
      sender({ state: 'error', detail: 'x' }),
      sender({ name: 'B', state: 'error', detail: 'y' }),
    ]);
    expect(channelSummary(both).text).toBe('2 outputs have an error');
  });

  it('summary line: waiting for a receiver is amber; off is grey; no outputs', () => {
    expect(channelSummary(channel({}, [sender({ state: 'waiting', receivers: 0 })]))).toEqual({
      light: 'amber',
      text: '1 output waiting for a receiver',
    });
    expect(channelSummary(channel({}, [sender({ state: 'off', receivers: 0 })]))).toEqual({
      light: 'grey',
      text: 'Outputs starting',
    });
    expect(
      channelSummary(channel({ ndi: { enabled: false, layout: null, fill_type: null, senders: [] } })),
    ).toEqual({ light: 'grey', text: 'No outputs' });
  });

  it('frame rate, dropped and duplicated line, with the time of the last drop', () => {
    expect(framesLine(channel())).toBe('Frame rate 59.94 / 59.94 · Dropped 0 · Duplicated 2');
    expect(droppedIsAmber(channel())).toBe(false);
    const dropped = channel({
      frames: {
        rate_fps: 58.9,
        nominal_fps: 59.94,
        dropped: 3,
        duplicated: 2,
        last_drop_utc_ms: 1_700_000_000_000,
        submit_blocked: 0,
        pair_partial: 0,
      },
    });
    expect(framesLine(dropped, () => '14:12:40')).toBe(
      'Frame rate 58.9 / 59.94 · Dropped 3 · Duplicated 2 (last: 14:12:40)',
    );
    expect(droppedIsAmber(dropped)).toBe(true);
    expect(fps(60)).toBe('60');
    expect(fps(0)).toBe('0');
    expect(fps(29.97)).toBe('29.97');
    expect(clockTime(Date.UTC(2026, 0, 1, 12, 34, 56))).toMatch(/^\d\d:\d\d:56$/);
  });

  it('output rows: status words and receivers', () => {
    expect(senderLabel(sender())).toBe('NDI  NOPLAYOUT Main');
    expect(senderStatus(sender())).toBe('Sending');
    expect(sender().receivers).toBe(2);
    expect(senderStatus(sender({ state: 'waiting', receivers: 0 }))).toBe('Waiting for a receiver');
    expect(senderStatus(sender({ state: 'error', detail: 'NDI Runtime not installed' }))).toBe(
      'Error: NDI Runtime not installed',
    );
    expect(senderStatus(sender({ state: 'error', detail: null }))).toBe('Error');
    expect(senderStatus(sender({ state: 'slow' }))).toBe('Slow');
    expect(senderStatus(sender({ state: 'off' }))).toBe('Off');
    expect(senderLight('sending')).toBe('green');
    expect(senderLight('waiting')).toBe('amber');
    expect(senderLight('slow')).toBe('amber');
    expect(senderLight('error')).toBe('red');
    expect(senderLight('off')).toBe('grey');
  });

  it('receivers changing is reflected per row', () => {
    const before = channel({}, [sender({ receivers: 0, state: 'waiting' })]);
    const after = channel({}, [sender({ receivers: 2, state: 'sending' })]);
    expect(before.ndi.senders[0].receivers).toBe(0);
    expect(channelSummary(before).light).toBe('amber');
    expect(after.ndi.senders[0].receivers).toBe(2);
    expect(channelSummary(after).light).toBe('green');
  });

  it('runtime missing: the red box shows with the install link; found or unknown hides it', () => {
    const missing = health({
      ndi: {
        runtime: {
          state: 'missing',
          version: null,
          searched: ['/usr/local/lib/libndi.dylib'],
          detail: 'not found',
          install_url: 'https://ndi.link/NDIRedistV6Apple',
        },
      },
    });
    const r = runtimeMissing(missing);
    expect(r?.state).toBe('missing');
    expect(installUrl(r)).toBe('https://ndi.link/NDIRedistV6Apple');
    expect(installUrl(null)).toBe('https://ndi.video');
    expect(
      runtimeMissing(
        health({
          ndi: { runtime: { state: 'ok', version: '6.3.2.0', searched: [], detail: null, install_url: null } },
        }),
      ),
    ).toBeNull();
    expect(runtimeMissing(health())).toBeNull();
    expect(runtimeMissing(null)).toBeNull();
  });

  it('an M1 engine without channels shows no block', () => {
    expect(channels(health())).toEqual([]);
    expect(channels(health({ channels: [channel()] }))).toHaveLength(1);
    expect(programHeader('Main')).toBe('PROGRAM · Main · renderer output');
  });
});
