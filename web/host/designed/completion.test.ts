// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createDesignedRuntime } from '../../designed/runtime';
import { evaluate } from '../../designed/evaluator';
import type { DesignedRuntime } from '../../designed/runtime-contract';
import { HostRuntime } from '../runtime';
import type { Action, HostUp } from '../protocol';
import { document as fixture, format, load, ts } from './support';

const runtimes: DesignedRuntime[] = [];
const hosts: HostRuntime[] = [];
const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
const checkpoint = async (runtime: DesignedRuntime) => (await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} })).result;
function designed(durationMs: number, stepMs = durationMs) {
  const doc = fixture();
  doc.segments[0].durationMs = durationMs;
  doc.segments[0].tracks[0].keyframes[1].timeMs = durationMs;
  doc.segments[1].durationMs = stepMs;
  doc.segments[2].durationMs = durationMs;
  doc.actions = [{ kind: 'jumpToSegment', id: 'jump', name: 'Jump', segmentId: 'step' }];
  const runtime = createDesignedRuntime(doc, { documentHash: 'e'.repeat(64) });
  runtimes.push(runtime);
  return { runtime, doc };
}
beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(0); });
afterEach(async () => {
  for (const host of hosts.splice(0)) host.close();
  for (const runtime of runtimes.splice(0)) await runtime.dispose({});
  vi.useRealTimers();
});

describe('Designed completion budget (ADR0144 r12)', () => {
  it.each(['play', 'stop', 'jump'] as const)('65000 ms %s uses its caller-specific completion without cutting its visual timeline', async kind => {
    const { runtime, doc } = designed(65000);
    await runtime.load(load());
    let result: unknown;
    const pending = kind === 'play' ? runtime.playAction({}) : kind === 'stop' ? runtime.stopAction({}) : runtime.customAction({ id: 'jump', payload: {} });
    void pending.then(value => { result = value; });
    await flush();
    if (kind === 'stop') expect(result).toBeUndefined();
    else expect(result).toEqual(kind === 'play' ? { statusCode: 200, currentStep: 0 } : { statusCode: 200 });
    const state = await checkpoint(runtime);
    expect(state.currentSegment).toMatchObject({ segmentId: kind === 'play' ? 'in' : kind === 'stop' ? 'out' : 'step', startTs: ts(), explicitCut: false });
    if (kind === 'play') expect(evaluate(doc, state, ts(1000)).properties.r.x).toBeCloseTo(100 * 1000 / 65000);
    expect(evaluate(doc, state, ts(1000)).clocks.c.valueMs).toBe(69000);
    if (kind === 'stop') {
      await vi.advanceTimersByTimeAsync(3999); expect(result).toBeUndefined();
      await vi.advanceTimersByTimeAsync(1); expect(result).toEqual({ statusCode: 200 });
      expect(evaluate(doc, state, ts(4000)).timeMs).toBe(4000);
    }
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each([2000, 4000, 4001])('OUT %s ms completes at the original-timestamp capped deadline', async duration => {
    const { runtime } = designed(duration);
    await runtime.load(load());
    let result: unknown;
    void runtime.stopAction({}).then(value => { result = value; });
    await flush(); expect(result).toBeUndefined();
    const deadline = Math.min(duration, 4000);
    await vi.advanceTimersByTimeAsync(deadline - 1); expect(result).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1); expect(result).toEqual({ statusCode: 200 });
    expect((await checkpoint(runtime)).currentSegment?.explicitCut).toBe(false);
  });

  it('a skipped long stop still resolves at entry', async () => {
    const { runtime } = designed(65000);
    await runtime.load(load());
    expect(await runtime.stopAction({ skipAnimation: true })).toEqual({ statusCode: 200 });
    expect((await checkpoint(runtime)).currentSegment?.explicitCut).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('a long stop timestamp 1500 ms in the past waits only 2500 ms', async () => {
    const { runtime } = designed(65000);
    await runtime.load(load());
    let result: unknown;
    void runtime.stopAction({ v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(1500) } }).then(value => { result = value; });
    await flush(); expect(result).toBeUndefined();
    await vi.advanceTimersByTimeAsync(2499); expect(result).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1); expect(result).toEqual({ statusCode: 200 });
  });

  it('a stop already past its capped deadline resolves immediately without a visual cut', async () => {
    const { runtime } = designed(65000);
    await runtime.load(load());
    expect(await runtime.stopAction({ v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(4500) } })).toEqual({ statusCode: 200 });
    expect((await checkpoint(runtime)).currentSegment?.explicitCut).toBe(false);
  });

  it.each([4000, 4001])('%s ms uses the exact entered-duration boundary', async duration => {
    const { runtime } = designed(duration);
    await runtime.load(load());
    let result: unknown;
    void runtime.playAction({}).then(value => { result = value; });
    await flush();
    if (duration === 4001) expect(result).toEqual({ statusCode: 200, currentStep: 0 });
    else {
      expect(result).toBeUndefined();
      await vi.advanceTimersByTimeAsync(3999); expect(result).toBeUndefined();
      await vi.advanceTimersByTimeAsync(1); expect(result).toEqual({ statusCode: 200, currentStep: 0 });
    }
  });

  it('a long entered duration resolves even when its remaining duration would be short', async () => {
    const { runtime } = designed(65000);
    await runtime.load(load());
    let result: unknown;
    void runtime.playAction({ v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(64900) } }).then(value => { result = value; });
    await flush(); expect(result).toEqual({ statusCode: 200, currentStep: 0 });
  });

  it.each([[65000, 1000], [1000, 65000]])('overlap %s then %s retains each call payload and resolves every earlier promise', async (firstMs, secondMs) => {
    const { runtime } = designed(firstMs, secondMs);
    await runtime.load(load());
    let first: unknown, second: unknown;
    void runtime.playAction({}).then(value => { first = value; });
    void runtime.playAction({}).then(value => { second = value; });
    await flush();
    expect(first).toEqual(firstMs > 4000 ? { statusCode: 200, currentStep: 0 } : undefined);
    expect(second).toEqual(secondMs > 4000 ? { statusCode: 200, currentStep: 1 } : undefined);
    await vi.advanceTimersByTimeAsync(999);
    expect(firstMs > 4000 ? second : first).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1);
    expect(first).toEqual({ statusCode: 200, currentStep: 0 });
    expect(second).toEqual({ statusCode: 200, currentStep: 1 });
    expect((await checkpoint(runtime)).currentSegment?.segmentId).toBe('step');
  });

  it('a short action still waits only the remaining original-timestamp duration', async () => {
    const { runtime } = designed(4000);
    await runtime.load(load());
    let result: unknown;
    void runtime.playAction({ v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(3000) } }).then(value => { result = value; });
    await vi.advanceTimersByTimeAsync(999); expect(result).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1); expect(result).toEqual({ statusCode: 200, currentStep: 0 });
  });

  it('real HostRuntime invoke commits long natural play at entry and does not defer checkpoint', async () => {
    const { runtime } = designed(65000);
    const play = vi.spyOn(runtime, 'playAction');
    const sent: HostUp[] = [];
    const host = new HostRuntime({ send: message => { sent.push(message); }, now: () => performance.now(),
      create: async () => ({ graphic: runtime, surface: { show() {}, remove() {} }, manifest: { stepCount: 2, v_noplayout: { recovery: 'checkpoint' } } }) });
    hosts.push(host);
    const action = (seq: number, method: Action['method'], params = {}): Action => ({ type: 'Action', revision: seq, seq, ts: ts(), instanceId: 'long', generation: 1, method, params });
    await host.receive({ type: 'TimeSync', serverNow: ts() });
    await host.receive(action(1, 'load', { graphicUrl: '/graphics/test/manifest.ograf.json', renderCharacteristics: format, data: {}, layer: 1 }));
    await flush();
    await host.receive(action(2, 'playAction', { skipAnimation: false }));
    await flush();
    const atEntry = sent.find(message => message.type === 'Result' && message.seq === 2);
    await host.receive({ type: 'Checkpoint', instanceId: 'long', generation: 1 });
    await flush();
    // RED must expose the real invoke timeout's 504, not just an absent immediate Result.
    await vi.advanceTimersByTimeAsync(5000);
    expect(sent.find(message => message.type === 'Result' && message.seq === 2)).toMatchObject({ statusCode: 200, currentStep: 0 });
    expect(atEntry).toMatchObject({ statusCode: 200, currentStep: 0 });
    expect(play).toHaveBeenCalledWith(expect.objectContaining({ skipAnimation: false, v_noplayout: expect.objectContaining({ replay: false, skipAnimationRequested: false }) }));
    expect(host.inspect('long', 1)?.currentStep).toBe(0);
    // Read the real private instance state without changing the host's public API.
    const instances = (host as unknown as { instances: Map<string, { stateSeq: number }> }).instances;
    expect(instances.get('long')?.stateSeq).toBe(2);
    expect(host.lastAppliedSeq).toBe(2);
    expect(sent.filter(message => message.type === 'CheckpointDeferred')).toEqual([]);
    expect(sent).toContainEqual(expect.objectContaining({ type: 'CheckpointResult', frontierSeq: 2, state: expect.objectContaining({ currentSegment: expect.objectContaining({ segmentId: 'in', explicitCut: false }) }) }));
  });

  it('real HostRuntime returns long OUT 200 at 4000 ms and commits atEnd', async () => {
    const { runtime } = designed(65000);
    const sent: HostUp[] = [];
    const host = new HostRuntime({ send: message => { sent.push(message); }, now: () => performance.now(),
      create: async () => ({ graphic: runtime, surface: { show() {}, remove() {} }, manifest: { stepCount: 2 } }) });
    hosts.push(host);
    const action = (seq: number, method: Action['method'], params = {}): Action => ({ type: 'Action', revision: seq, seq, ts: ts(), instanceId: 'out', generation: 1, method, params });
    await host.receive({ type: 'TimeSync', serverNow: ts() });
    await host.receive(action(1, 'load', { graphicUrl: '/graphics/test/manifest.ograf.json', renderCharacteristics: format, data: {}, layer: 1 }));
    await flush();
    await host.receive(action(2, 'stopAction', { skipAnimation: false }));
    await flush();
    const result = () => sent.find(message => message.type === 'Result' && message.seq === 2);
    expect(result()).toBeUndefined();
    await vi.advanceTimersByTimeAsync(3999); expect(result()).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1); expect(result()).toMatchObject({ statusCode: 200 });
    expect(host.inspect('out', 1)?.atEnd).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(sent.filter(message => message.type === 'Result' && message.seq === 2)).toHaveLength(1);
    expect(result()).toMatchObject({ statusCode: 200 });
  });
});
