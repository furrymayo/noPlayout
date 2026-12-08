// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../../lib/hotkeys.ts';
import { ApiError } from '../../lib/api.ts';
import ActionForm from './ActionForm.svelte';
let instance: ReturnType<typeof mount> | null = null;
let stop: () => void;
const transport = vi.fn(); const send = vi.fn(async (_payload: Record<string, unknown>) => {}); const cancel = vi.fn();
const schema = { type: 'object', properties: { clock: { type: 'string' }, points: { type: 'integer' } } };
function show() {
  instance = mount(ActionForm, { target: document.body, props: { actionName: 'Set clock', label: '10 Scorebug', schema, send, onClose: cancel } }); flushSync();
}
const key = (target: EventTarget, key: string, code = key, ctrlKey = false) => target.dispatchEvent(new KeyboardEvent('keydown', { key, code, ctrlKey, bubbles: true, cancelable: true }));
beforeEach(() => {
  document.body.innerHTML = ''; transport.mockClear(); send.mockClear(); cancel.mockClear();
  stop = install(window, { context: () => ({ screen: 'playout', dialogOpen: false, fieldFocused: isFieldElement(document.activeElement) }), bindings: DEFAULT_BINDINGS, layout: 'standard',
    onKey: (resolved) => { if (resolved.kind === 'fieldBlur' || resolved.kind === 'fieldCommit') (document.activeElement as HTMLElement)?.blur(); else transport(resolved); } });
});
afterEach(() => { stop(); if (instance) unmount(instance); instance = null; vi.restoreAllMocks(); });
describe('action payload form inside the real capturing hotkey layer', () => {
  it('Enter sends filled keys once and does not invoke transport', async () => {
    show(); const input = document.querySelector('input')!; input.focus(); input.value = '7:43'; input.dispatchEvent(new Event('input', { bubbles: true }));
    key(input, 'Enter'); await new Promise((r) => setTimeout(r, 0));
    expect(send).toHaveBeenCalledExactlyOnceWith({ clock: '7:43' }); expect(cancel).toHaveBeenCalledOnce(); expect(transport).not.toHaveBeenCalled();
  });
  it('one Esc leaves the field, a second cancels; Ctrl+Enter and Space never become transport', async () => {
    show(); const input = document.querySelector('input')!; input.focus();
    key(input, 'Enter', 'Enter', true); key(input, ' ', 'Space');
    expect(send).not.toHaveBeenCalled(); expect(transport).not.toHaveBeenCalled();
    key(input, 'Escape'); flushSync(); expect(document.activeElement).not.toBe(input); expect(cancel).not.toHaveBeenCalled();
    key(document.activeElement!, 'Escape'); flushSync(); expect(cancel).toHaveBeenCalledOnce(); expect(transport).not.toHaveBeenCalled();
  });
  it('a 422 maps to a field and invalid numeric raw text cannot send the previous number', async () => {
    send.mockImplementationOnce(async () => { throw new ApiError({ route: 'itemAction', status: 422, title: 'Check the highlighted fields.', kind: 'invalid', errors: [{ path: '/clock', message: 'Clock format' }] }); });
    show(); (document.querySelector('[data-testid="action-send"]') as HTMLButtonElement).click(); await new Promise((r) => setTimeout(r, 0)); flushSync();
    expect(document.body.textContent).toContain('Clock format'); expect(cancel).not.toHaveBeenCalled();
    const input = document.querySelectorAll('input')[1]!; input.value = '12'; input.dispatchEvent(new Event('input', { bubbles: true })); input.value = '-'; input.dispatchEvent(new Event('input', { bubbles: true }));
    (document.querySelector('[data-testid="action-send"]') as HTMLButtonElement).click(); await new Promise((r) => setTimeout(r, 0));
    expect(send).toHaveBeenCalledTimes(1);
  });
});
