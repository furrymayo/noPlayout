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
import { parseEditorMessage } from '../editor-protocol';
import { browserLoader } from '../loader';
import { document as fixture, load, ts } from './support';

const hash = 'e'.repeat(64);
const mount = () => { const node = document.createElement('div'); document.body.append(node); return node; };
const checkpoint = async (runtime: DesignedRuntime) => (await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} })).result;
const visibility = (node: HTMLElement, id: string) => node.querySelector<HTMLElement>(`[data-designed-id="${id}"]`)!.style.visibility;
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

describe('private eye presentation stays on the editor page (D4.2)', () => {
  it('the renderer protocol (program/preview/web roles) refuses a setPresentation message; only the editor envelope accepts it', () => {
    const message = JSON.stringify({ type: 'EditorCommand', command: { kind: 'setPresentation', instanceId: 'i', generation: 1, requestId: 'q1', hiddenElementIds: ['r'] } });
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
