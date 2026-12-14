// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createDesignedRuntime } from '../../designed/runtime';
import type { DesignedRuntime, EditorController } from '../../designed/runtime-contract';
import { EDITOR_HOOK, type EditorMount, type EditorObservation } from '../../designed/editor-hook';
import { EditorPage } from '../editor-session';
import { parseEditorMessage, type EditorDown, type EditorUp } from '../editor-protocol';
import { parseHostMessage } from '../validation';
import type { Role, Snapshot } from '../protocol';
import { document as fixture, format, load, ts } from './support';

const hash = 'e'.repeat(64);
const checkpointBytes = async (runtime: DesignedRuntime) => JSON.stringify((await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} })).result);
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

function animationFrames() {
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { frames.push(cb); return frames.length; });
  vi.stubGlobal('cancelAnimationFrame', vi.fn());
  return frames;
}

describe('CR1 private resume', () => {
  it.each([false, true])('resumes the nonzero canonical seek without changing other state (loop=%s)', async loop => {
    let now = 1000; vi.spyOn(performance, 'now').mockImplementation(() => now);
    const frames = animationFrames();
    const node = document.createElement('div') as EditorMount; document.body.append(node);
    let controller!: EditorController; const observations: EditorObservation[] = [];
    node[EDITOR_HOOK] = { attachController: c => { controller = c; }, observe: o => observations.push(o) };
    const runtime = createDesignedRuntime(fixture(), { documentHash: hash, mount: node });
    await runtime.load(load());
    const checkpoint = await checkpointBytes(runtime);
    controller.setData({ value: 5000, running: false }); controller.seek('in', 250); controller.loop(loop);
    controller.setPresentation({ hiddenElementIds: ['r'] });
    const rect = node.querySelector<HTMLElement>('[data-designed-id="r"]')!;
    const clock = node.querySelector<HTMLElement>('[data-designed-id="c"]')!;
    const clockText = clock.textContent;
    const style = rect.getAttribute('style');
    expect(observations.at(-1)).toEqual({ segmentId: 'in', timeMs: 250, paused: true, loop });
    expect(clockText).toBe('0:05'); expect(rect.style.left).toBe('25px');
    // Receipt time must be re-anchored, not charged for time spent paused before resume.
    now = 9000; controller.resume();
    expect(observations.at(-1)).toEqual({ segmentId: 'in', timeMs: 250, paused: false, loop });
    expect(rect.getAttribute('style')).toBe(style); expect(clock.textContent).toBe(clockText);
    expect(await checkpointBytes(runtime)).toBe(checkpoint);
    now = 9125; frames.shift()!(now);
    expect(observations.at(-1)).toEqual({ segmentId: 'in', timeMs: 375, paused: false, loop });
    expect(rect.style.left).toBe('37.5px'); expect(rect.style.visibility).toBe('hidden');
    expect(clock.textContent).toBe(clockText); expect(await checkpointBytes(runtime)).toBe(checkpoint);
    // Repeated resume while already playing must not rewind or reset the receipt anchor.
    now = 9175; controller.resume();
    expect(observations.at(-1)?.timeMs).toBe(425);
    controller.pause(); now = 20000; controller.resume();
    expect(observations.at(-1)).toEqual({ segmentId: 'in', timeMs: 425, paused: false, loop });
    expect(await checkpointBytes(runtime)).toBe(checkpoint);
    await runtime.dispose({});
  });

  it('refuses unloaded, missing-editor-seek, reset and disposed state before mutation', async () => {
    let controller!: EditorController;
    const runtime = createDesignedRuntime(fixture(), { documentHash: hash, editor: { attachController: c => { controller = c; } } });
    expect(() => controller.resume()).toThrow('graphic is not loaded');
    await runtime.load(load()); const checkpoint = await checkpointBytes(runtime);
    expect(() => controller.resume()).toThrow('editor seek is not set');
    expect(await checkpointBytes(runtime)).toBe(checkpoint);
    controller.seek('in', 250);
    await runtime.load(load()); // A new load invalidates the previous canonical editor seek.
    expect(() => controller.resume()).toThrow('editor seek is not set');
    expect(await checkpointBytes(runtime)).toBe(checkpoint);
    controller.seek('in', 250); await runtime.dispose({});
    expect(() => controller.resume()).toThrow('graphic is not loaded');
  });

  it('validates the ordinary private target and is never a program host message', () => {
    const command = { kind: 'resume', instanceId: 'doc', generation: 1, requestId: 'r' };
    expect(parseEditorMessage(JSON.stringify({ type: 'EditorCommand', command }))).toEqual({ type: 'EditorCommand', command });
    expect(() => parseHostMessage(JSON.stringify({ type: 'EditorCommand', command }))).toThrow();
    for (const bad of [{ ...command, instanceId: '' }, { ...command, generation: -1 }, { ...command, generation: 1.5 }, { ...command, requestId: '' }, { ...command, requestId: undefined }]) {
      expect(() => parseEditorMessage(JSON.stringify({ type: 'EditorCommand', command: bad }))).toThrow('Invalid editor command');
    }
  });

  it('dispatches resume through the existing paint-bound own-result path and refuses wrong targets/state', async () => {
    animationFrames(); let now = 0; vi.spyOn(performance, 'now').mockImplementation(() => now);
    const sent: EditorUp[] = []; const paints: (() => void)[] = [];
    const page = new EditorPage({ send: m => sent.push(m), now: () => now, afterPaint: cb => paints.push(cb),
      async create(_params, identity) {
        const node = document.createElement('div'); document.body.append(node); page.prepare(node, identity);
        return { graphic: createDesignedRuntime(fixture(), { documentHash: hash, mount: node }), surface: { show() {}, remove() { node.remove(); } }, manifest: { stepCount: 2 } };
      },
    });
    const snapshot: Snapshot = { type: 'Snapshot', revision: 1, lastSeq: 1, serverNow: ts(), flags: [], layers: [{ layer: 1, instanceId: 'doc', generation: 1, graphicUrl: '/editor/doc.ograf.json', dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(), journal: [] }] };
    await page.receive(snapshot);
    const command = (requestId: string, kind: 'seek' | 'resume' | 'pause', target = { instanceId: 'doc', generation: 1 }): EditorDown => ({ type: 'EditorCommand', command: { ...target, requestId, ...(kind === 'seek' ? { kind, segmentId: 'in', timeMs: 250 } : { kind }) } });
    const results = () => sent.filter(m => m.type === 'EditorCommandResult');
    await page.receive(command('missing-seek', 'resume'));
    expect(results().at(-1)).toMatchObject({ requestId: 'missing-seek', statusCode: 422, painted: false });
    await page.receive(command('unknown', 'resume', { instanceId: 'other', generation: 1 }));
    await page.receive(command('stale', 'resume', { instanceId: 'doc', generation: 2 }));
    expect(results().slice(-2)).toMatchObject([{ requestId: 'unknown', statusCode: 404, painted: false }, { requestId: 'stale', statusCode: 404, painted: false }]);
    await page.receive(command('seek', 'seek')); paints.shift()!();
    now = 9000; await page.receive(command('resume', 'resume'));
    expect(results().some(m => m.requestId === 'resume')).toBe(false);
    paints.shift()!();
    expect(results().at(-1)).toMatchObject({ requestId: 'resume', instanceId: 'doc', generation: 1, statusCode: 200, painted: true, observation: { segmentId: 'in', timeMs: 250, paused: false, loop: false } });
    expect(results().filter(m => m.requestId === 'resume')).toHaveLength(1);
    now += 100; await page.receive(command('pause', 'pause')); paints.shift()!();
    expect(results().at(-1)).toMatchObject({ requestId: 'pause', observation: { timeMs: 350, paused: true } });
    await page.receive(command('cancelled', 'resume')); page.close(); paints.shift()!();
    expect(results().some(m => m.requestId === 'cancelled')).toBe(false);
  });

  it.each(['program', 'preview'] satisfies Role[])('refuses resume on a %s page without scheduling a result paint', async role => {
    const send = vi.fn(); const afterPaint = vi.fn(); const create = vi.fn();
    const page = new EditorPage({ send, afterPaint, create, now: () => 0, role });
    await page.receive(parseEditorMessage(JSON.stringify({ type: 'EditorCommand', command: { kind: 'resume', instanceId: 'doc', generation: 1, requestId: 'refused' } })));
    expect(send).toHaveBeenCalledExactlyOnceWith({ type: 'EditorCommandResult', requestId: 'refused', instanceId: 'doc', generation: 1, statusCode: 403, statusMessage: 'Editor commands are for the editor role only', painted: false });
    expect(create).not.toHaveBeenCalled(); expect(afterPaint).not.toHaveBeenCalled(); page.close();
  });
});
