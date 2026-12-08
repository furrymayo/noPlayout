import { describe, expect, it } from 'vitest';
import {
  type ChannelHealth,
  type ChildHealth,
  type EngineStatus,
  GLYPH,
  type Health,
  LATE_FRAMES_HOVER_TAIL,
  MONITOR_CONNECTING_MS,
  MONITOR_HEALTH_BUTTON,
  RUNTIME_FOUND_TEXT,
  type RuntimeHealth,
  type RuntimeNotice,
  type SenderHealth,
  type SenderState,
  channelSummary,
  channelTitle,
  channelTone,
  channels,
  clockTime,
  droppedIsAmber,
  fps,
  framesLine,
  framesSegments,
  installUrl,
  monitorConnecting,
  monitorNoPicture,
  monitorNoPictureNote,
  programHeader,
  rendererLine,
  runtimeMissing,
  runtimeNotice,
  senderHover,
  senderLabel,
  senderStatus,
  senderTone,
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
  it('shows startup progress even if a child has already answered Health', () => {
    // The Rust IPC mode is authoritative until the startup worker publishes its result.
    const starting: EngineStatus = { ...status(child()), mode: 'starting' };
    expect(statusLine({ ...starting, health: null })).toBe('Engine: starting…');
    expect(statusLine(starting)).toBe('Engine: starting…');
  });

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

describe('Health channel block (UI.md rev 4.1 §6)', () => {
  const states = (...list: SenderState[]) =>
    channel({}, list.map((state, i) => sender({ name: `S${i}`, state, receivers: state === 'sending' ? 1 : 0 })));

  it('summary line: one case per state, with the glyph and tone the tokens name', () => {
    expect(channelSummary(states('error'))).toEqual({ tone: 'error', glyph: '!', text: '1 output has an error' });
    expect(channelSummary(states('error', 'error'))).toEqual({
      tone: 'error',
      glyph: '!',
      text: '2 outputs have an error',
    });
    expect(channelSummary(states('slow'))).toEqual({ tone: 'warn', glyph: '▲', text: '1 output sending late frames' });
    expect(channelSummary(states('slow', 'slow'))).toEqual({
      tone: 'warn',
      glyph: '▲',
      text: '2 outputs sending late frames',
    });
    expect(channelSummary(states('waiting'))).toEqual({
      tone: 'warn',
      glyph: '▲',
      text: '1 output waiting for a receiver',
    });
    expect(channelSummary(states('waiting', 'waiting'))).toEqual({
      tone: 'warn',
      glyph: '▲',
      text: '2 outputs waiting for receivers',
    });
    expect(channelSummary(states('off'))).toEqual({ tone: 'off', glyph: '○', text: 'Outputs starting…' });
    expect(channelSummary(states('sending'))).toEqual({ tone: 'ok', glyph: '●', text: 'All outputs sending' });
    expect(channelSummary(states('sending', 'sending')).text).toBe('All outputs sending');
    expect(
      channelSummary(channel({ ndi: { enabled: false, layout: null, fill_type: null, senders: [] } })),
    ).toEqual({ tone: 'off', glyph: '○', text: 'No outputs turned on' });
    expect(channelTitle(channel())).toBe('Main · 1080p59.94');
    // ADR 0111: a 2160p channel (NOPLAYOUT_SIZE=3840x2160) carries its real geometry and label.
    const uhd = channel({ format: { width: 3840, height: 2160, rate_num: 50, rate_den: 1, label: '2160p50' } });
    expect(uhd.format.width).toBe(3840);
    expect(channelTitle(uhd)).toBe('Main · 2160p50');
  });

  it('summary line: worst wins, error → late frames → waiting → starting → sending', () => {
    expect(channelSummary(states('error', 'slow', 'waiting', 'off', 'sending')).text).toBe('1 output has an error');
    expect(channelSummary(states('slow', 'waiting', 'off', 'sending')).text).toBe('1 output sending late frames');
    expect(channelSummary(states('waiting', 'off', 'sending')).text).toBe('1 output waiting for a receiver');
    expect(channelSummary(states('off', 'sending')).text).toBe('Outputs starting…');
    expect(channelSummary(states('sending', 'sending')).text).toBe('All outputs sending');
    expect(channelTone(states('error', 'sending'))).toBe('error');
    expect(channelTone(states('waiting', 'sending'))).toBe('warn');
    expect(channelTone(states('off', 'sending'))).toBe('off');
    expect(channelTone(states('sending'))).toBe('ok');
  });

  it('counts are numerals that agree with the noun', () => {
    expect(channelSummary(states('waiting', 'waiting', 'waiting')).text).toBe('3 outputs waiting for receivers');
    expect(channelSummary(states('error', 'error', 'error')).text).toBe('3 outputs have an error');
    expect(channelSummary(states('error', 'waiting')).text).toBe('1 output has an error');
  });

  it('frames line: "(last hh:mm:ss)" sits right after Dropped, only once a drop happened', () => {
    expect(framesLine(channel())).toBe('Frame rate 59.94 / 59.94 · Dropped 0 · Duplicated 2');
    expect(droppedIsAmber(channel())).toBe(false);
    const frames = {
      rate_fps: 58.9,
      nominal_fps: 59.94,
      dropped: 3,
      duplicated: 2,
      last_drop_utc_ms: 1_700_000_000_000,
      submit_blocked: 0,
      pair_partial: 0,
    };
    const dropped = channel({ frames });
    expect(framesLine(dropped, () => '14:12:40')).toBe(
      'Frame rate 58.9 / 59.94 · Dropped 3 (last 14:12:40) · Duplicated 2',
    );
    expect(framesSegments(dropped, () => '14:12:40')).toEqual([
      { text: 'Frame rate 58.9 / 59.94', amber: false },
      { text: 'Dropped 3 (last 14:12:40)', amber: true },
      { text: 'Duplicated 2', amber: false },
    ]);
    expect(droppedIsAmber(dropped)).toBe(true);
    // A stale time with the counters reset shows no "(last …)".
    expect(framesLine(channel({ frames: { ...frames, dropped: 0 } }), () => '14:12:40')).toBe(
      'Frame rate 58.9 / 59.94 · Dropped 0 · Duplicated 2',
    );
    expect(fps(60)).toBe('60');
    expect(fps(0)).toBe('0');
    expect(fps(29.97)).toBe('29.97');
    expect(clockTime(Date.UTC(2026, 0, 1, 12, 34, 56))).toMatch(/^\d\d:\d\d:56$/);
  });

  it('output rows: each status cell, its glyph and tone, receivers', () => {
    expect(senderLabel(sender())).toBe('NDI  NOPLAYOUT Main');
    expect(sender().receivers).toBe(2);
    expect(senderStatus(sender({ state: 'sending' }))).toBe('Sending');
    expect(senderStatus(sender({ state: 'waiting', receivers: 0 }))).toBe('Waiting for a receiver');
    expect(senderStatus(sender({ state: 'slow' }))).toBe('Sending · late frames');
    expect(senderStatus(sender({ state: 'off' }))).toBe('Starting…');
    expect(senderStatus(sender({ state: 'error', detail: 'NDI Runtime not installed' }))).toBe(
      'Not sending: NDI Runtime not installed',
    );
    expect(senderStatus(sender({ state: 'error', detail: null }))).toBe('Not sending');
    expect(senderTone('sending')).toBe('ok');
    expect(senderTone('waiting')).toBe('warn');
    expect(senderTone('slow')).toBe('warn');
    expect(senderTone('error')).toBe('error');
    expect(senderTone('off')).toBe('off');
    expect(GLYPH).toEqual({ ok: '●', warn: '▲', error: '!', off: '○' });
  });

  it('late frames hover: the output\'s "A frame took … at …" plus the fixed tail; nothing elsewhere', () => {
    expect(senderHover(sender({ state: 'slow', detail: 'A frame took 312 ms to send at 14:12:40' }))).toBe(
      "A frame took 312 ms to send at 14:12:40 (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    );
    expect(LATE_FRAMES_HOVER_TAIL).toBe(
      "(limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    );
    expect(senderHover(sender({ state: 'slow', detail: null }))).toBeNull();
    expect(senderHover(sender({ state: 'sending', detail: 'x' }))).toBeNull();
  });

  it('late frames hover: the output\'s "@⟨utc_ms⟩" becomes the local clock (ADR 0101)', () => {
    const seen: number[] = [];
    const fmt = (ms: number) => {
      seen.push(ms);
      return '14:12:40';
    };
    expect(senderHover(sender({ state: 'slow', detail: 'A frame took 312 ms to send at @1764512345678' }), fmt)).toBe(
      "A frame took 312 ms to send at 14:12:40 (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.",
    );
    expect(seen).toEqual([1764512345678]);
    // The default formatter is the same local clock as the Dropped segment.
    const utc = Date.UTC(2026, 10, 30, 14, 12, 40);
    expect(senderHover(sender({ state: 'slow', detail: `A frame took 312 ms to send at @${utc}` }))).toBe(
      `A frame took 312 ms to send at ${clockTime(utc)} ${LATE_FRAMES_HOVER_TAIL}`,
    );
    // A detail without the marker is shown as it is; a marker elsewhere is not touched.
    expect(senderHover(sender({ state: 'slow', detail: 'A frame took 9 ms to send at @12 x' }))).toBe(
      `A frame took 9 ms to send at @12 x ${LATE_FRAMES_HOVER_TAIL}`,
    );
  });

  it('receivers changing is reflected per row', () => {
    const before = channel({}, [sender({ receivers: 0, state: 'waiting' })]);
    const after = channel({}, [sender({ receivers: 2, state: 'sending' })]);
    expect(before.ndi.senders[0].receivers).toBe(0);
    expect(channelSummary(before).tone).toBe('warn');
    expect(after.ndi.senders[0].receivers).toBe(2);
    expect(channelSummary(after).tone).toBe('ok');
  });

  const runtime = (state: RuntimeHealth['state']): RuntimeHealth => ({
    state,
    version: state === 'ok' ? '6.3.2.0' : null,
    searched: [],
    detail: null,
    install_url: state === 'missing' ? 'https://ndi.link/NDIRedistV6Apple' : null,
  });

  it('runtime missing: the red box shows with the install link; found or unknown hides it', () => {
    const missing = health({ ndi: { runtime: runtime('missing') } });
    const r = runtimeMissing(missing);
    expect(r?.state).toBe('missing');
    expect(installUrl(r)).toBe('https://ndi.link/NDIRedistV6Apple');
    expect(installUrl(null)).toBe('https://ndi.video');
    expect(runtimeMissing(health({ ndi: { runtime: runtime('ok') } }))).toBeNull();
    expect(runtimeMissing(health())).toBeNull();
    expect(runtimeMissing(null)).toBeNull();
  });

  it('the runtime box is one per Health, not per channel', () => {
    // Two channels with error rows: one notice, which is the top-of-Health box.
    const two = health({
      ndi: { runtime: runtime('missing') },
      channels: [
        channel({ id: '1', name: 'Main' }, [sender({ state: 'error', detail: 'NDI Runtime not installed' })]),
        channel({ id: '2', name: 'Video Board' }, [sender({ name: 'VB', state: 'error', detail: 'NDI Runtime not installed' })]),
      ],
    });
    expect(channels(two)).toHaveLength(2);
    expect(runtimeNotice(null, two)).toBe('missing');
    for (const ch of channels(two)) {
      expect(channelSummary(ch).text).toBe('1 output has an error');
      expect(senderStatus(ch.ndi.senders[0])).toBe('Not sending: NDI Runtime not installed');
    }
  });

  it('after Check again finds the runtime: the neutral line, until no output is still Starting…', () => {
    expect(RUNTIME_FOUND_TEXT).toBe('NDI® Runtime found. Outputs are starting.');
    const missing = health({ ndi: { runtime: runtime('missing') }, channels: [states('error', 'error')] });
    const starting = health({ ndi: { runtime: runtime('ok') }, channels: [states('off', 'off')] });
    const half = health({ ndi: { runtime: runtime('ok') }, channels: [states('sending', 'off')] });
    const up = health({ ndi: { runtime: runtime('ok') }, channels: [states('sending', 'waiting')] });
    let n: RuntimeNotice = null;
    n = runtimeNotice(n, missing);
    expect(n).toBe('missing');
    n = runtimeNotice(n, missing);
    expect(n).toBe('missing');
    n = runtimeNotice(n, starting);
    expect(n).toBe('found');
    n = runtimeNotice(n, half);
    expect(n).toBe('found');
    n = runtimeNotice(n, up);
    expect(n).toBeNull();
    // Once gone it does not come back for a later health poll.
    expect(runtimeNotice(n, starting)).toBeNull();
    // An app that starts with the runtime present never shows the line.
    expect(runtimeNotice(null, starting)).toBeNull();
    expect(runtimeNotice(null, up)).toBeNull();
    // Missing again (runtime removed) brings the box back.
    expect(runtimeNotice('found', missing)).toBe('missing');
    // Unknown (no verdict yet) shows nothing.
    expect(runtimeNotice(null, health({ ndi: { runtime: runtime('unknown') } }))).toBeNull();
    expect(runtimeNotice('found', health({ ndi: { runtime: runtime('unknown') } }))).toBeNull();
  });

  it('an M1 engine without channels shows no block', () => {
    expect(channels(health())).toEqual([]);
    expect(channels(health({ channels: [channel()] }))).toHaveLength(1);
    expect(programHeader('Main')).toBe('PROGRAM · Main · renderer output');
  });
});

describe('Program monitor words (UI.md rev 4.1 §2.2)', () => {
  it('names the channel from health, never "No signal"', () => {
    expect(monitorConnecting('Main')).toBe("Connecting to Main's renderer…");
    expect(monitorNoPicture('Main')).toBe("No picture from Main's renderer");
    expect(monitorNoPictureNote('Main')).toBe(
      "This is the monitor only. Health shows whether Main's outputs are sending.",
    );
    expect(monitorNoPicture('Video Board')).toBe("No picture from Video Board's renderer");
    expect(MONITOR_HEALTH_BUTTON).toBe('Health');
    expect(MONITOR_CONNECTING_MS).toBe(3000);
    for (const f of [monitorConnecting, monitorNoPicture, monitorNoPictureNote]) {
      expect(f('Main')).not.toContain('No signal');
    }
  });
});
