// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorPage } from '../editor-session';
import { parseEditorMessage, type EditorDown, type EditorUp } from '../editor-protocol';
import { createDesignedRuntime } from '../../designed/runtime';
import type { EditorMount } from '../../designed/editor-hook';
import type { LoadParams, Snapshot } from '../protocol';
import type { InstanceIdentity } from '../runtime';
import { document as fixture, format, ts } from './support';

const hash = 'e'.repeat(64);
const flush = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };
/** A fake isolated editor session: the page's graphic is created directly from the runtime
 * factory with mount:this exactly like E's generated default class, with no editor injection. */
function setup() {
  const stage = document.createElement('div'); document.body.append(stage);
  const sent: EditorUp[] = [];
  let mount: HTMLElement | undefined;
  const page = new EditorPage({
    send: m => sent.push(m), now: () => performance.now(),
    async create(_params: LoadParams, identity: InstanceIdentity) {
      const graphic = document.createElement('div') as EditorMount;
      page.prepare(graphic, identity);
      mount = graphic;
      const runtime = createDesignedRuntime(fixture(), { documentHash: hash, mount: graphic });
      stage.append(graphic);
      return { graphic: runtime, surface: { show() {}, remove() { graphic.remove(); } }, manifest: { stepCount: 2, v_noplayout: { recovery: 'checkpoint' } } };
    },
  });
  const snapshot: Snapshot = { type: 'Snapshot', revision: 1, lastSeq: 1, serverNow: ts(0), flags: [], layers: [{ layer: 1, instanceId: 'doc', generation: 1, graphicUrl: '/editor/doc.ograf.json', dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(0), journal: [] }] };
  return { page, sent, stage, snapshot, mount: () => mount! };
}
afterEach(() => { document.body.replaceChildren(); vi.useRealTimers(); });

describe('private editor page adapter (ADR 0144 §10, ADR 0145 §11)', () => {
  it('attaches the controller through the mount hook only when the page prepared the element', async () => {
    const { page, sent, snapshot } = setup();
    await page.receive(snapshot);
    expect(sent.some(m => m.type === 'Synced')).toBe(true);
    // An exported graphic in an ordinary host has no hook: the runtime exposes only OGraf methods.
    const plain = document.createElement('div');
    const runtime = createDesignedRuntime(fixture(), { documentHash: hash, mount: plain });
    await runtime.load({ data: {}, renderType: 'realtime', renderCharacteristics: format });
    expect((plain as EditorMount).v_noplayoutEditor).toBeUndefined();
    await runtime.dispose({});
  });
  it('applies seek/play/pause/loop/setData/presentation commands, answers after a paint and reports observations', async () => {
    vi.useFakeTimers();
    const { page, sent, snapshot, mount } = setup();
    await page.receive(snapshot); await flush();
    const target = { instanceId: 'doc', generation: 1 };
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'a', kind: 'seek', segmentId: 'in', timeMs: 500 } });
    await vi.advanceTimersByTimeAsync(50);
    const rect = mount().querySelector<HTMLElement>('[data-designed-id="r"]')!;
    expect(rect.style.left).toBe('50px');
    const result = sent.find(m => m.type === 'EditorCommandResult' && m.requestId === 'a');
    expect(result).toMatchObject({ statusCode: 200, painted: true, observation: { segmentId: 'in', timeMs: 500, paused: true, loop: false } });
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'b', kind: 'setPresentation', leaseId: 'lease', documentRevision: 1, editSequence: 1, draftHash: hash, hiddenElementIds: ['r'] } });
    await vi.advanceTimersByTimeAsync(50);
    expect(rect.style.visibility).toBe('hidden');
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'c', kind: 'setData', data: { value: 5000 } } });
    await vi.advanceTimersByTimeAsync(50);
    expect(mount().querySelector<HTMLElement>('[data-designed-id="c"]')!.textContent).toBe('0:05');
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'd', kind: 'loop', enabled: true } });
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'e', kind: 'play', segmentId: 'in' } });
    await vi.advanceTimersByTimeAsync(50);
    expect(sent.find(m => m.type === 'EditorCommandResult' && m.requestId === 'e')).toMatchObject({ statusCode: 200, observation: { paused: false, loop: true } });
    await page.receive({ type: 'EditorCommand', command: { ...target, requestId: 'f', kind: 'pause' } });
    await vi.advanceTimersByTimeAsync(50);
    expect(sent.find(m => m.type === 'EditorCommandResult' && m.requestId === 'f')).toMatchObject({ statusCode: 200, observation: { paused: true } });
    // The playout journal is untouched by editor controls: the checkpoint state is still 'loaded'.
    expect(sent.filter(m => m.type === 'Result')).toEqual([]);
  });
  it('refuses commands for an unknown instance/generation or malformed payloads without touching the graphic', async () => {
    const { page, sent, snapshot, mount } = setup();
    await page.receive(snapshot); await flush();
    await page.receive({ type: 'EditorCommand', command: { instanceId: 'doc', generation: 2, requestId: 'x', kind: 'seek', segmentId: 'in', timeMs: 500 } });
    await page.receive({ type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'y', kind: 'seek', segmentId: 'missing', timeMs: 500 } });
    await page.receive({ type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'z', kind: 'setData', data: { nope: 1 } } });
    await flush();
    expect(sent.filter(m => m.type === 'EditorCommandResult').map(m => [m.requestId, m.statusCode])).toEqual([['x', 404], ['y', 422], ['z', 422]]);
    expect(mount().querySelector<HTMLElement>('[data-designed-id="r"]')!.style.left).toBe('0px');
  });
  it('parses host messages and editor commands strictly, refusing anything else', () => {
    const command: EditorDown = { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'r', kind: 'seek', segmentId: 'in', timeMs: 1 } };
    expect(parseEditorMessage(JSON.stringify(command))).toEqual(command);
    expect(parseEditorMessage(JSON.stringify({ type: 'TimeSync', serverNow: ts(1) }))).toEqual({ type: 'TimeSync', serverNow: ts(1) });
    for (const bad of [
      { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'r', kind: 'seek', segmentId: 'in', timeMs: -1 } },
      { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'r', kind: 'teleport' } },
      { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, kind: 'pause' } },
      { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'r', kind: 'setData', data: [] } },
      { type: 'EditorCommand', command: { instanceId: 'doc', generation: 1, requestId: 'r', kind: 'setPresentation', hiddenElementIds: [1] } },
      { type: 'Register' },
    ]) expect(() => parseEditorMessage(JSON.stringify(bad))).toThrow();
  });
});
