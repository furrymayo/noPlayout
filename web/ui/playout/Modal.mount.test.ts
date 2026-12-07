// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import LibraryPicker from './library/LibraryPicker.svelte';
import { library, resetLibrary } from './library/library.svelte.ts';
import { resetUi } from '../lib/ui.svelte.ts';
let instance: ReturnType<typeof mount> | null;
afterEach(async () => { if (instance) await unmount(instance); instance = null; document.body.innerHTML = ''; resetLibrary(); resetUi(); });
describe('Custom modal focus', () => {
  it('traps Tab, blocks background focus, and returns focus on unmount', async () => {
    const outside = document.createElement('button'); document.body.append(outside); outside.focus();
    library.graphics = [];
    instance = mount(LibraryPicker, { target: document.body, props: { onadd() {}, onimport() {}, onclose() {} } }); flushSync(); await Promise.resolve();
    const dialog = document.querySelector('[role="dialog"]') as HTMLElement;
    const buttons = [...dialog.querySelectorAll('button')];
    buttons.at(-1)!.focus(); buttons.at(-1)!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(buttons[0]);
    outside.focus(); expect(dialog.contains(document.activeElement)).toBe(true);
    await unmount(instance); instance = null; await Promise.resolve(); expect(document.activeElement).toBe(outside);
  });
  it('does not treat Ctrl+Enter as the default action', async () => {
    const add = vi.fn();
    library.graphics = [{ id: 'g', manifestId: 'g', name: 'Graphic', current: 'h', thumbnails: [], versions: [], manifestUrl: '' }];
    instance = mount(LibraryPicker, { target: document.body, props: { onadd: add, onimport() {}, onclose() {} } }); flushSync(); await Promise.resolve();
    (document.querySelector('[data-testid="picker-card"]') as HTMLElement).click(); flushSync();
    (document.querySelector('[role="dialog"]') as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', ctrlKey: true, bubbles: true }));
    expect(add).not.toHaveBeenCalled();
  });
});
