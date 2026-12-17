// @vitest-environment happy-dom
// D4.2 (franky, 2026-12-13): the private eye (`setPresentation`, hiddenElementIds) is preview-only on
// the editor page. These tests pin the three guarantees the runtime and host already give by
// construction: (1) program/preview/web pages have no path to it: the renderer protocol refuses the
// command, an ordinary host mount carries no editor hook and the OGraf surface has no such action;
// (2) it never enters clean capture: a checkpoint cut while elements are hidden carries no hidden
// ids, and a page restored from it shows everything; (3) on the editor page it is visibility only.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createDesignedRuntime } from '../../designed/runtime';
import { EDITOR_HOOK, type EditorMount } from '../../designed/editor-hook';
import type { DesignedRuntime, EditorController } from '../../designed/runtime-contract';
import { parseHostMessage } from '../validation';
import { parseEditorMessage, type EditorDown, type EditorUp } from '../editor-protocol';
import { EditorPage } from '../editor-session';
import { HostRuntime } from '../runtime';
import type { InstanceIdentity } from '../runtime';
import type { LoadParams, Role, Snapshot } from '../protocol';
import { browserLoader } from '../loader';
import { document as fixture, format, load, ts } from './support';

const hash = 'e'.repeat(64);
/** The D4.2 contract's draft identity (PreviewDraftIdentity minus requestId). */
const identity = { leaseId: 'lease-1', documentRevision: 2, editSequence: 4, draftHash: hash };
const mount = () => { const node = document.createElement('div'); document.body.append(node); return node; };
const checkpoint = async (runtime: DesignedRuntime) => (await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} })).result;
const visibility = (node: HTMLElement, id: string) => node.querySelector<HTMLElement>(`[data-designed-id="${id}"]`)!.style.visibility;
const flush = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); vi.useRealTimers(); });

/** A fake isolated editor session, as in editor-page.test.ts, with a selectable connection role. */
function session(role?: Role) {
  const stage = document.createElement('div'); document.body.append(stage);
  const sent: EditorUp[] = []; let mounted: HTMLElement | undefined;
  const page = new EditorPage({
    send: m => sent.push(m), now: () => performance.now(), afterPaint: cb => cb(), ...(role ? { role } : {}),
    async create(_params: LoadParams, id: InstanceIdentity) {
      const graphic = document.createElement('div') as EditorMount; page.prepare(graphic, id); mounted = graphic;
      const runtime = createDesignedRuntime(fixture(), { documentHash: hash, mount: graphic }); stage.append(graphic);
      return { graphic: runtime, surface: { show() {}, remove() { graphic.remove(); } }, manifest: { stepCount: 2, v_noplayout: { recovery: 'checkpoint' } } };
    },
  });
  const snapshot: Snapshot = { type: 'Snapshot', revision: 1, lastSeq: 1, serverNow: ts(0), flags: [], layers: [{ layer: 1, instanceId: 'doc', generation: 1, graphicUrl: '/editor/doc.ograf.json', dataAtLoad: {}, renderCharacteristics: format, loadTs: ts(0), journal: [] }] };
  const target = { instanceId: 'doc', generation: 1 };
  const present = (requestId: string, hiddenElementIds: string[], extra: Partial<typeof identity> = {}): EditorDown =>
    ({ type: 'EditorCommand', command: { ...target, requestId, kind: 'setPresentation', ...identity, ...extra, hiddenElementIds } });
  const result = (requestId: string) => sent.find(m => m.type === 'EditorCommandResult' && m.requestId === requestId) as Extract<EditorUp, { type: 'EditorCommandResult' }> | undefined;
  return { page, sent, snapshot, target, present, result, mount: () => mounted! };
}

describe('private eye presentation stays on the editor page (D4.2)', () => {
  it('the renderer protocol (program/preview/web roles) refuses a setPresentation message; only the editor envelope accepts it', () => {
    const message = JSON.stringify({ type: 'EditorCommand', command: { kind: 'setPresentation', instanceId: 'i', generation: 1, requestId: 'q1', ...identity, hiddenElementIds: ['r'] } });
    expect(() => parseHostMessage(message)).toThrow('Invalid host protocol message');
    expect(() => parseHostMessage(JSON.stringify({ type: 'setPresentation', hiddenElementIds: ['r'] }))).toThrow('Invalid host protocol message');
    expect(parseEditorMessage(message)).toMatchObject({ type: 'EditorCommand', command: { kind: 'setPresentation', hiddenElementIds: ['r'] } });
  });

  it('an ordinary host mount (program/preview/web page, no editor hook) exposes no controller and no custom action that hides elements', async () => {
    const d = fixture(); const node = mount();
    // What browserLoader gives a program/preview page: prepare is undefined, so the element never carries the hook.
    const loader = browserLoader(document.createElement('div'), 'program');
    expect(loader).toBeDefined();
    expect((node as EditorMount)[EDITOR_HOOK]).toBeUndefined();
    const runtime = createDesignedRuntime(d, { documentHash: hash, mount: node });
    await runtime.load(load());
    expect(visibility(node, 'r')).toBe('visible');
    // The OGraf surface has no presentation action: an unknown custom action is refused and changes nothing.
    const refused = await runtime.customAction({ id: 'setPresentation', payload: { hiddenElementIds: ['r'] } } as never);
    expect(refused.statusCode).toBeGreaterThanOrEqual(400);
    expect(visibility(node, 'r')).toBe('visible');
    expect(JSON.stringify(await checkpoint(runtime))).not.toContain('hidden');
    await runtime.dispose({});
  });

  it('on the editor page it is visibility only: clean capture carries no hidden ids and a page restored from that cut shows everything', async () => {
    const d = fixture(); const node = mount(); let controller!: EditorController;
    const editor = createDesignedRuntime(d, { documentHash: hash, mount: node, editor: { attachController: c => { controller = c; } } });
    await editor.load(load());
    const before = await checkpoint(editor);
    controller.setPresentation({ hiddenElementIds: ['r'] });
    expect(visibility(node, 'r')).toBe('hidden'); expect(visibility(node, 'c')).toBe('visible');
    const cut = await checkpoint(editor);
    expect(cut).toEqual(before); // presentation is not state
    expect(JSON.stringify(cut)).not.toContain('hidden');
    // A program page restored from that cut: everything visible.
    const programNode = mount(); const program = createDesignedRuntime(d, { documentHash: hash, mount: programNode });
    await program.load(load(0, true));
    expect(await program.customAction({ id: 'v_noplayout_restore', payload: { state: cut, cutTs: ts(0), nowTs: ts(10) } })).toMatchObject({ statusCode: 200 });
    expect(visibility(programNode, 'r')).toBe('visible');
    // And on the editor page itself the eye is reversible and survives a seek without leaking into state.
    controller.seek('step', 100);
    expect(visibility(node, 'r')).toBe('hidden');
    controller.setPresentation({ hiddenElementIds: [] });
    expect(visibility(node, 'r')).toBe('visible');
    expect(await checkpoint(editor)).toEqual(before);
    await editor.dispose({}); await program.dispose({});
  });
});

describe('editor session presentation command (D4.2 contract mapping)', () => {
  it('validates the draft identity strictly: every PreviewDraftIdentity field, a 64-hex draftHash, unique non-empty ids', () => {
    const ok = { type: 'EditorCommand', command: { kind: 'setPresentation', instanceId: 'doc', generation: 1, requestId: 'q', ...identity, hiddenElementIds: ['r', 'c'] } };
    expect(parseEditorMessage(JSON.stringify(ok))).toEqual(ok);
    expect(parseEditorMessage(JSON.stringify({ ...ok, command: { ...ok.command, hiddenElementIds: [] } }))).toEqual({ ...ok, command: { ...ok.command, hiddenElementIds: [] } });
    const bad: Record<string, unknown>[] = [
      { leaseId: undefined }, { leaseId: '' }, { leaseId: 7 },
      { documentRevision: undefined }, { documentRevision: -1 }, { documentRevision: 1.5 }, { documentRevision: '2' },
      { editSequence: undefined }, { editSequence: -1 }, { editSequence: Number.MAX_SAFE_INTEGER + 2 },
      { draftHash: undefined }, { draftHash: 'E'.repeat(64) }, { draftHash: 'e'.repeat(63) }, { draftHash: 'e'.repeat(65) }, { draftHash: 'zz'.repeat(32) },
      { hiddenElementIds: undefined }, { hiddenElementIds: 'r' }, { hiddenElementIds: [''] }, { hiddenElementIds: [1] }, { hiddenElementIds: ['r', 'r'] }, { hiddenElementIds: [{ id: 'r' }] },
      { hiddenElementIds: Array.from({ length: 4097 }, (_, i) => `e${i}`) },
    ];
    for (const change of bad) expect(() => parseEditorMessage(JSON.stringify({ ...ok, command: { ...ok.command, ...change } })), JSON.stringify(change).slice(0, 60)).toThrow('Invalid editor command');
    // The other commands did not gain the identity requirement.
    expect(parseEditorMessage(JSON.stringify({ type: 'EditorCommand', command: { kind: 'pause', instanceId: 'doc', generation: 1, requestId: 'p' } }))).toMatchObject({ command: { kind: 'pause' } });
  });

  it('last wins per lease: an older (documentRevision, editSequence) is stale and changes nothing; equal or newer applies; leases are independent', async () => {
    const s = session(); await s.page.receive(s.snapshot); await flush();
    const rect = () => visibility(s.mount(), 'r'), clock = () => visibility(s.mount(), 'c');
    await s.page.receive(s.present('a', ['r'])); await flush();
    expect(s.result('a')).toMatchObject({ statusCode: 200, painted: true }); expect(rect()).toBe('hidden');
    // Stale: lower editSequence on the same revision.
    await s.page.receive(s.present('b', [], { editSequence: 3 })); await flush();
    expect(s.result('b')).toMatchObject({ statusCode: 409, painted: false }); expect(rect()).toBe('hidden');
    // Stale: lower documentRevision even with a higher editSequence.
    await s.page.receive(s.present('c', [], { documentRevision: 1, editSequence: 99 })); await flush();
    expect(s.result('c')).toMatchObject({ statusCode: 409 }); expect(rect()).toBe('hidden');
    // Equal: a later toggle on the same draft wins.
    await s.page.receive(s.present('d', ['c'])); await flush();
    expect(s.result('d')).toMatchObject({ statusCode: 200 }); expect(rect()).toBe('visible'); expect(clock()).toBe('hidden');
    // Newer revision wins and raises the mark.
    await s.page.receive(s.present('e', ['r', 'c'], { documentRevision: 3, editSequence: 0 })); await flush();
    expect(s.result('e')).toMatchObject({ statusCode: 200 }); expect(rect()).toBe('hidden'); expect(clock()).toBe('hidden');
    expect(s.page.presentation('lease-1')).toEqual({ documentRevision: 3, editSequence: 0, hiddenElementIds: ['r', 'c'] });
    await s.page.receive(s.present('f', [], { documentRevision: 2, editSequence: 4 })); await flush();
    expect(s.result('f')).toMatchObject({ statusCode: 409 }); expect(rect()).toBe('hidden');
    // Another lease has its own mark: its first command applies whatever its sequence.
    await s.page.receive(s.present('g', [], { leaseId: 'lease-2', documentRevision: 0, editSequence: 0 })); await flush();
    expect(s.result('g')).toMatchObject({ statusCode: 200 }); expect(rect()).toBe('visible');
    expect(s.page.presentation('lease-2')).toEqual({ documentRevision: 0, editSequence: 0, hiddenElementIds: [] });
    expect(s.page.presentation('lease-3')).toBeUndefined();
    s.page.close(); expect(s.page.presentation('lease-1')).toBeUndefined();
  });

  it('is ignored on any non-editor role: 403, nothing applied, no mark', async () => {
    for (const role of ['program', 'preview', 'web-program', 'web-fill', 'web-key'] as const) {
      const s = session(role); await s.page.receive(s.snapshot); await flush();
      await s.page.receive(s.present('x', ['r'])); await flush();
      expect(s.result('x'), role).toMatchObject({ statusCode: 403, painted: false });
      expect(visibility(s.mount(), 'r'), role).toBe('visible');
      expect(s.page.presentation('lease-1'), role).toBeUndefined();
      s.page.close(); document.body.replaceChildren();
    }
    // And a plain program HostRuntime page cannot even parse the envelope.
    const plain = new HostRuntime({ send: () => {}, create: () => Promise.reject(new Error('unused')), now: () => 0 });
    expect(() => plain.receive(parseHostMessage(JSON.stringify({ type: 'EditorCommand', command: { kind: 'setPresentation', instanceId: 'doc', generation: 1, requestId: 'q', ...identity, hiddenElementIds: ['r'] } })))).toThrow('Invalid host protocol message');
  });

  it('never reaches a checkpoint cut or a program restore: the editor page cuts clean state and a program page restored from it shows everything', async () => {
    const s = session();
    // Load through an Action (not a bare Snapshot) so the instance has a settled frontier to cut at.
    const layer = s.snapshot.layers[0];
    s.page.host.receive({ type: 'TimeSync', serverNow: ts(0) });
    s.page.host.receive({ type: 'Action', revision: 1, seq: 1, ts: ts(0), instanceId: 'doc', generation: 1, method: 'load', params: { graphicUrl: layer.graphicUrl, data: {}, renderCharacteristics: format, layer: 1 } }); await flush();
    await s.page.receive(s.present('a', ['r', 'c'])); await flush();
    expect(s.result('a')).toMatchObject({ statusCode: 200 });
    expect(visibility(s.mount(), 'r')).toBe('hidden');
    s.page.host.receive({ type: 'Checkpoint', instanceId: 'doc', generation: 1 }); await flush();
    const cut = s.sent.find(m => m.type === 'CheckpointResult') as Extract<EditorUp, { type: 'CheckpointResult' }>;
    expect(cut).toBeDefined();
    expect(JSON.stringify(cut.state)).not.toMatch(/hidden|presentation|lease/);
    // A program page restored from that cut: everything visible, and the state is the editor page's state.
    const stage = document.createElement('div'); document.body.append(stage); let programMount: HTMLElement | undefined;
    const sent: EditorUp[] = [];
    const program = new HostRuntime({ send: m => sent.push(m), now: () => performance.now(), presentation: 'program', async create() {
      programMount = document.createElement('div'); stage.append(programMount);
      return { graphic: createDesignedRuntime(fixture(), { documentHash: hash, mount: programMount }), surface: { show() {}, remove() {} }, manifest: { stepCount: 2, v_noplayout: { recovery: 'checkpoint' } } };
    } });
    await program.receive({ ...s.snapshot, lastSeq: 1, layers: [{ ...s.snapshot.layers[0], checkpoint: { state: cut.state, frontierSeq: 1, cutTs: ts(5) } }] }); await flush();
    expect(sent.at(-1)).toEqual({ type: 'Synced', seq: 1 });
    expect(visibility(programMount!, 'r')).toBe('visible'); expect(visibility(programMount!, 'c')).toBe('visible');
    program.close(); s.page.close();
  });
});
