// D16: adopted review-u0web P6, using the binding structural field, never message parsing.
import { expect, it } from 'vitest';
import type { Degraded } from '../lib/types.ts';
import { channelLights, degradedChannels } from './lights.ts';
import { tabsFor } from '../playout/monitors/monitors.ts';
it.each(['Video Board, starting the NDI sender', 'Board, restarting the renderer', 'Display, starting the channel'])('P6 structural channelId drives lights and badge for %s', step => {
  const degraded = [{ channelId: '2', step, error: 'x', undoError: 'y' }] as Degraded[];
  expect([...degradedChannels(degraded)]).toEqual(['2']);
  expect(channelLights({ ids: ['1', '2'], name: id => id, health: null, degraded }).map(l => l.tone)).toEqual(['off', 'error']);
  expect(tabsFor({ ids: ['1', '2'], name: id => id, active: '1', playout: null, channels: undefined, degraded, now: new Date(0) }).map(t => t.degraded)).toEqual([false, true]);
});
it('null channelId does not parse a channel number out of a human message', () => {
  const degraded = [{ channelId: null, step: 'channel 2 in a listener error', error: '', undoError: '' }] as Degraded[];
  expect(degradedChannels(degraded).size).toBe(0);
});
