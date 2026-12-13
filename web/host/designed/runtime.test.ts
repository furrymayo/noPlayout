// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createDesignedRuntime } from '../../designed/runtime';
import { evaluate } from '../../designed/evaluator';
import type { DesignedRuntime, DesignedState, EditorController } from '../../designed/runtime-contract';
import type { Element } from '../../shared/designed';
import { document as fixture, format, load, ts, style, transform } from './support';
const hash = 'e'.repeat(64);
const checkpoint = async (runtime: DesignedRuntime) => (await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} })).result;
const mount = () => { const node = document.createElement('div'); document.body.append(node); return node; };
afterEach(() => { document.body.replaceChildren(); vi.useRealTimers(); });
describe('Designed OGraf runtime', () => {
  it('loads real DOM elements, maps steps/stop and returns a generation-bound result under overlap', async () => {
    vi.useFakeTimers(); let now = 0; const node = mount();
    const d = fixture();
    const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node });
    expect(await runtime.load({ ...load(), v_noplayout: { ts: ts(), replay: false, serverNow: () => ts(now) } })).toMatchObject({ statusCode: 200 });
    expect(node.querySelector('[data-designed-id="r"]')).not.toBeNull();
    const a = runtime.playAction({}); const b = runtime.playAction({});
    now = 1000; await vi.advanceTimersByTimeAsync(1000);
    expect(await a).toEqual({ statusCode: 200, currentStep: 0 }); expect(await b).toEqual({ statusCode: 200, currentStep: 1 });
    expect(await runtime.playAction({ skipAnimation: true })).toEqual({ statusCode: 200 });
    expect(await runtime.stopAction({ skipAnimation: true })).toEqual({ statusCode: 200 });
    await runtime.dispose({}); expect(node.children.length).toBe(0);
  });
  it('preserves explicit cut intent separately from forced replay skips and captures synchronously', async () => {
    vi.useFakeTimers(); const d = fixture(); const runtime = createDesignedRuntime(d, { documentHash: hash });
    await runtime.load(load());
    await runtime.playAction({ skipAnimation: true, v_noplayout: { ts: ts(), replay: true, skipAnimationRequested: false, serverNow: () => ts(500) } });
    const capture = runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} });
    await runtime.updateAction({ data: { value: 9000 }, skipAnimation: true });
    const state = (await capture).result;
    expect(state.data.value).toBe(70000); expect(state.currentSegment?.explicitCut).toBe(false);
    expect(evaluate(d, state, ts(500)).properties.r.x).toBe(50);
    await runtime.playAction({ goto: 0, skipAnimation: true, v_noplayout: { ts: ts(500), replay: true, skipAnimationRequested: true, serverNow: () => ts(500) } });
    expect((await checkpoint(runtime)).currentSegment?.explicitCut).toBe(true);
    await runtime.dispose({});
  });
  it('rejects malformed restore/data without changing state; uses exact injected fingerprint', async () => {
    const d = fixture(); const runtime = createDesignedRuntime(d, { documentHash: hash }); await runtime.load(load());
    const state = await checkpoint(runtime);
    for (const corrupt of [null, { ...state, version: 2 }, { ...state, documentHash: 'a'.repeat(64) }, { ...state, data: { value: 'bad' } }, { ...state, clocks: {} }, { ...state, baseProperties: {} }]) {
      expect(await runtime.customAction({ id: 'v_noplayout_restore', payload: { state: corrupt as DesignedState, cutTs: ts(), nowTs: ts(500) } })).toMatchObject({ statusCode: 422 });
      expect(await checkpoint(runtime)).toEqual(state);
    }
    expect(await runtime.updateAction({ data: { value: 1, no: 2 } })).toMatchObject({ statusCode: 422 });
    expect(await checkpoint(runtime)).toEqual(state); await runtime.dispose({});
  });
  it('uses the same evaluator for editor canonical seek, paused time and presentation filtering', async () => {
    const d = fixture(); const node = mount(); let controller!: EditorController;
    const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node, editor: { attachController: c => { controller = c; } } });
    await runtime.load(load()); controller.seek('in', 500);
    expect(node.querySelector<HTMLElement>('[data-designed-id="r"]')?.style.left).toBe('50px');
    controller.setPresentation({ hiddenElementIds: ['r'] });
    expect(node.querySelector<HTMLElement>('[data-designed-id="r"]')?.style.visibility).toBe('hidden');
    controller.setPresentation({ hiddenElementIds: [] }); controller.seek('step', 500);
    expect(node.querySelector<HTMLElement>('[data-designed-id="r"]')?.style.left).toBe('100px');
    expect((await checkpoint(runtime)).phase).toBe('loaded'); // seek never journals a play
    await runtime.dispose({});
  });
  it('renders shape/group/text/image/clock properties without HTML or outside asset fetching', async () => {
    const d = fixture(); const image = 'b'.repeat(64); d.assets[image] = { extension: 'png', mediaType: 'image/png' };
    d.elements.push({ kind: 'group', id: 'g', name: 'Group', transform: { ...transform, rotation: 15 }, bindings: {}, properties: { mask: 'ellipse' } },
      { kind: 'text', id: 't', name: 'Text', parentId: 'g', transform, bindings: {}, properties: { text: '<img src=x onerror=fail()>', style: { ...style, tracking: 2, align: 'right', overflow: 'ellipsis' } } },
      { kind: 'image', id: 'i', name: 'Image', transform, bindings: {}, properties: { assetHash: image, fit: 'cover' } });
    d.elements[0].properties = { fill: { kind: 'linear', angle: 45, stops: [{ offset: 0, colour: '#000000' }, { offset: 1, colour: '#ffffff' }] }, border: { width: 2, colour: '#ff0000' }, radius: 8 };
    const node = mount(); const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node });
    await runtime.load(load());
    const text = node.querySelector<HTMLElement>('[data-designed-id="t"]')!;
    expect(text.textContent).toBe('<img src=x onerror=fail()>'); expect(text.querySelector('img')).toBeNull();
    expect(text.style.letterSpacing).toBe('2px'); expect(text.parentElement?.dataset.designedId).toBe('g');
    expect(node.querySelector<HTMLImageElement>('img')?.getAttribute('src')).toContain(`assets/${image}.png`);
    expect(node.querySelector<HTMLElement>('[data-designed-id="r"]')?.style.background).toContain('linear-gradient');
    await runtime.dispose({});
  });
  it('completes a timed action after the REMAINING original-timestamp duration, generation-bound under supersession', async () => {
    vi.useFakeTimers(); const d = fixture(); const runtime = createDesignedRuntime(d, { documentHash: hash });
    let now = 0; const input = (time: number) => ({ ts: ts(time), replay: false, serverNow: () => ts(now) });
    await runtime.load({ ...load(), v_noplayout: input(0) });
    // A 1000 ms segment whose action is already 700 ms old waits only 300 ms more.
    now = 700; let settled = false; const late = runtime.playAction({ v_noplayout: input(0) }).then(r => { settled = true; return r; });
    await vi.advanceTimersByTimeAsync(299); expect(settled).toBe(false);
    await vi.advanceTimersByTimeAsync(1); expect(await late).toEqual({ statusCode: 200, currentStep: 0 });
    // An action older than its duration (cold replay) resolves at once; a later call does not unsettle the earlier result.
    now = 5000; expect(await runtime.playAction({ goto: 1, v_noplayout: input(2000) })).toEqual({ statusCode: 200, currentStep: 1 });
    const a = runtime.playAction({ goto: 0, v_noplayout: input(5000) }); const b = runtime.stopAction({ v_noplayout: input(5000) });
    await vi.advanceTimersByTimeAsync(1000);
    expect(await a).toEqual({ statusCode: 200, currentStep: 0 }); expect(await b).toEqual({ statusCode: 200 });
    expect((await checkpoint(runtime)).phase).toBe('ended');
    await runtime.dispose({});
  });
  it('M5-F4: a Number field update re-anchors the data-driven clock at its action ts with no added lag, at load and after a re-take', async () => {
    const d = fixture(); const clock = d.elements[1] as Extract<Element, { kind: 'clock' }>; clock.properties.source = 'data';
    const node = mount(); const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node });
    const text = () => node.querySelector<HTMLElement>('[data-designed-id="c"]')!.textContent;
    let now = 0; const input = (time: number, replay = false) => ({ ts: ts(time), replay, skipAnimationRequested: false, serverNow: () => ts(now) });
    // Load carries the value already linked by the show: it shows at the first paint, armed at the original load ts.
    await runtime.load({ ...load(), data: { value: 65000 }, v_noplayout: input(0) });
    expect(text()).toBe('1:05');
    now = 30000; // A data clock never free-runs between updates (D-009).
    expect(evaluate(d, await checkpoint(runtime), ts(now)).clocks.c).toEqual({ valueMs: 65000, text: '1:05', running: false });
    // Each linked update applies at its own action ts, even when delivered stale/replayed (forced skip): no wait, no lag.
    for (const [time, value, expected] of [[30000, 64000, '1:04'], [31000, 63000, '1:03'], [45000, 0, '0:00']] as const) {
      now = time + 95; // the host's delivery latency: the value must already show at the first paint after receipt
      expect(await runtime.updateAction({ data: { value }, skipAnimation: true, v_noplayout: input(time, true) })).toEqual({ statusCode: 200 });
      expect(text()).toBe(expected);
      expect((await checkpoint(runtime)).clocks.c).toEqual({ running: false, valueAtTs: value, ts: ts(time) });
    }
    // Re-take after time off air: the new load/play carries the current value at the new original ts.
    await runtime.stopAction({ skipAnimation: true, v_noplayout: input(50000) });
    now = 90000; await runtime.load({ ...load(), data: { value: 12000 }, v_noplayout: input(90000) });
    await runtime.playAction({ skipAnimation: true, v_noplayout: input(90000) });
    expect(text()).toBe('0:12');
    expect(evaluate(d, await checkpoint(runtime), ts(95000)).clocks.c.text).toBe('0:12');
    await runtime.dispose({});
  });
  it.each([0x13579, 0xc0ffee, 0x832ef315])('seed %s: every property and clock matches live, checkpoint+tail and load-frontier replay', async seed => {
    const d = fixture(); d.actions = [{ kind: 'setField', id: 'set', name: 'Set', fieldId: 'value', value: 50000 }, { kind: 'jumpToSegment', id: 'jump', name: 'Jump', segmentId: 'step' }];
    let random = seed >>> 0; const pick = (n: number) => { random = (Math.imul(random, 1664525) + 1013904223) >>> 0; return random % n; };
    let now = 0; const live = createDesignedRuntime(d, { documentHash: hash });
    const input = (time: number, replay: boolean) => ({ ts: ts(time), replay, skipAnimationRequested: false, serverNow: () => ts(now) });
    await live.load({ ...load(), v_noplayout: input(0, false) });
    const actions: { method: 'updateAction' | 'playAction' | 'stopAction' | 'customAction'; params: Record<string, unknown>; time: number }[] = [];
    let cut = await checkpoint(live), cutIndex = 0;
    for (let i = 0; i < 150; i++) {
      now += 1 + pick(4000); const kind = pick(6);
      const a = kind === 0 ? { method: 'playAction' as const, params: { goto: pick(2) } }
        : kind === 1 ? { method: 'stopAction' as const, params: {} }
        : kind === 2 ? { method: 'customAction' as const, params: { id: 'set', payload: {} } }
        : kind === 3 ? { method: 'customAction' as const, params: { id: 'jump', payload: {} } }
        : { method: 'updateAction' as const, params: { data: kind === 4 ? { value: pick(100000) } : { running: !!pick(2) } } };
      actions.push({ ...a, time: now });
      // Force transport skip while preserving live requested intent; no real-time waiting in this logic test.
      await (live[a.method] as (p: unknown) => Promise<unknown>)({ ...a.params, skipAnimation: true, v_noplayout: input(now, false) });
      if (pick(5) === 0) { cut = await checkpoint(live); cutIndex = actions.length; }
      if (pick(4) !== 0) continue;
      now += pick(2000);
      const expected = evaluate(d, await checkpoint(live), ts(now));
      for (const useCut of [false, true]) {
        const copy = createDesignedRuntime(d, { documentHash: hash });
        await copy.load({ ...load(), v_noplayout: input(0, true) });
        if (useCut) expect(await copy.customAction({ id: 'v_noplayout_restore', payload: { state: cut, cutTs: ts(actions[cutIndex - 1]?.time ?? 0), nowTs: ts(now) } })).toMatchObject({ statusCode: 200 });
        for (const a of actions.slice(useCut ? cutIndex : 0)) await (copy[a.method] as (p: unknown) => Promise<unknown>)({ ...a.params, skipAnimation: true, v_noplayout: input(a.time, true) });
        expect(evaluate(d, await checkpoint(copy), ts(now))).toEqual(expected);
        await copy.dispose({});
      }
    }
    await live.dispose({});
  });
});
