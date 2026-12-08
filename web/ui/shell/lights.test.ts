// UI.md §0.2: one light per channel, worst output wins, red with its one-line reason for a
// missing NDI runtime and a degraded settings step; the hover lists each output.
import { describe, expect, it } from 'vitest';
import type { ChannelHealth, SenderHealth } from '../health.ts';
import type { HealthView } from '../lib/types.ts';
import { channelLights, degradedChannels } from './lights.ts';

const sender = (name: string, state: SenderHealth['state']): SenderHealth => ({ name, kind: 'fill_alpha', state, receivers: 0, detail: null });

function channel(id: string, name: string, senders: SenderHealth[], enabled = true): ChannelHealth {
  return {
    id,
    name,
    format: { width: 1920, height: 1080, rate_num: 60000, rate_den: 1001, label: '1080p59.94' },
    frames: { rate_fps: 59.94, nominal_fps: 59.94, dropped: 0, duplicated: 0, last_drop_utc_ms: null, submit_blocked: 0, pair_partial: 0 },
    ndi: { enabled, layout: 'fill_alpha', fill_type: 'shaped', senders },
    test_pattern: false,
  };
}

function health(channels: ChannelHealth[], runtime: 'ok' | 'missing' = 'ok'): HealthView {
  return {
    engine: { state: 'running', version: '0.1', pid: 1, uptime_ms: 0 },
    renderer: { state: 'ok', pid: 2, version: null, cef_version: '156', chromium_version: null, paints: 0, detail: null },
    output: { state: 'ok', pid: 3, version: null, cef_version: null, chromium_version: null, paints: null, detail: null },
    ndi: { runtime: { state: runtime, version: null, searched: [], detail: null, install_url: null } },
    channels,
  };
}

const names = (id: string) => ({ '1': 'Main', '2': 'Video Board' })[id] ?? `Channel ${id}`;

describe('channelLights', () => {
  it('worst output wins; the hover lists each output', () => {
    const h = health([channel('1', 'Main', [sender('NOPLAYOUT Main', 'sending')]), channel('2', 'Video Board', [sender('NOPLAYOUT Video Board', 'waiting'), sender('NOPLAYOUT Video Board (key)', 'sending')])]);
    const lights = channelLights({ ids: ['1', '2'], name: names, health: h, degraded: [] });
    expect(lights.map((l) => [l.name, l.tone, l.reason])).toEqual([
      ['Main', 'ok', null],
      ['Video Board', 'warn', null],
    ]);
    expect(lights[1]?.hover).toBe('1 output waiting for a receiver\nNDI  NOPLAYOUT Video Board · Waiting for a receiver\nNDI  NOPLAYOUT Video Board (key) · Sending');
    expect(lights[1]).toHaveProperty('outputs', [
      { label: 'NDI  NOPLAYOUT Video Board', status: 'Waiting for a receiver', tone: 'warn', glyph: '▲' },
      { label: 'NDI  NOPLAYOUT Video Board (key)', status: 'Sending', tone: 'ok', glyph: '●' },
    ]);
  });

  it('a sender error is red with the summary as its reason', () => {
    const h = health([channel('1', 'Main', [sender('NOPLAYOUT Main', 'error')])]);
    const [l] = channelLights({ ids: ['1'], name: names, health: h, degraded: [] });
    expect(l?.tone).toBe('error');
    expect(l?.reason).toBe('1 output has an error');
  });

  it('a missing NDI runtime is red with "NDI Runtime not installed" on channels with NDI on', () => {
    const h = health([channel('1', 'Main', [sender('NOPLAYOUT Main', 'off')]), channel('2', 'Video Board', [], false)], 'missing');
    const lights = channelLights({ ids: ['1', '2'], name: names, health: h, degraded: [] });
    expect(lights[0]?.tone).toBe('error');
    expect(lights[0]?.reason).toBe('NDI Runtime not installed');
    expect(lights[1]?.tone).toBe('off');
    expect(lights[1]?.reason).toBeNull();
  });

  it('a degraded settings step turns its channel red with "Settings not fully applied"', () => {
    const h = health([channel('1', 'Main', [sender('NOPLAYOUT Main', 'sending')]), channel('2', 'Video Board', [sender('x', 'sending')])]);
    const degraded = [{ channelId: '2', step: 'Video Board, starting the NDI sender', error: "Changing Video Board's NDI mode failed", undoError: 'in use' }];
    const lights = channelLights({ ids: ['1', '2'], name: names, health: h, degraded });
    expect(lights[0]?.tone).toBe('ok');
    expect(lights[1]?.tone).toBe('error');
    expect(lights[1]?.reason).toBe('Settings not fully applied');
    expect(degradedChannels([{ channelId: null, step: 'server port', error: '', undoError: '' }]).size).toBe(0);
  });

  it('a channel without health yet is off, named from settings', () => {
    const lights = channelLights({ ids: ['1'], name: names, health: null, degraded: [] });
    expect(lights).toEqual([{ id: '1', name: 'Main', tone: 'off', reason: null, outputs: [], hover: '' }]);
  });
});
