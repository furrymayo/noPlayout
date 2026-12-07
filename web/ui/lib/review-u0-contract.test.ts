// Engine wire contract regression: compile-time checks and runtime smoke assertions.
import { expect, it } from 'vitest';
import type { ActionResponse, ChannelHealthView, ListenerStatus, OgrafAction } from './types.ts';
const clockedAction: ActionResponse = { channel: '1', renderer: 'active', dispatched: { seq: 1, instanceId: 'fixture', generation: 1, slot: { k: 5, epoch: 'fixture-output-clock' } } };
export const listenerStarting: ListenerStatus = { state: 'starting' };
export const listenerFailed: ListenerStatus = { state: 'failed', port: 8686, scope: 'localhost', reason: 'Port is already used.', suggestedPort: 8687 };
export const output: NonNullable<ChannelHealthView['output']> = { state: 'ok', pid: 1, version: null, cef_version: null, chromium_version: null, paints: null, detail: null };
export const noPayloadAction: OgrafAction = { id: 'startClock', name: 'Start clock', schema: null };
// @ts-expect-error The OGraf action name is required, not an optional UI fallback.
const nameless: OgrafAction = { id: 'invalid', schema: null };
void nameless;
it('accepts serde listener/output objects and null-payload OGraf actions', () => {
  expect(clockedAction.dispatched.slot).toEqual({ k: 5, epoch: 'fixture-output-clock' });
  expect(listenerStarting.state).toBe('starting');
  expect(listenerFailed.suggestedPort).toBe(8687);
  expect(output.state).toBe('ok');
  expect(noPayloadAction.schema).toBeNull();
});
