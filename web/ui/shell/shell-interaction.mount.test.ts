// @vitest-environment happy-dom
// Independent review: client security, actual DOM key dispatch and dialog focus.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { devEngine, engineStatus } from '../lib/app.ts';
import { DEFAULT_BINDINGS, install, isFieldElement, resolve } from '../lib/hotkeys.ts';
import { engineStateOf } from '../lib/session.svelte.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import TopBar from './TopBar.svelte';
import { dispatchKey } from './keys.ts';
import { closeDialog, openDialog, resetUi, ui } from '../lib/ui.svelte.ts';
import Dialogs from './Dialogs.svelte';
import Page from './Page.svelte';

let component: ReturnType<typeof mount> | undefined;
let uninstall: (() => void) | undefined;
beforeEach(() => { resetUi(); document.body.innerHTML = ''; localStorage.clear(); history.replaceState({}, '', '/'); });
afterEach(() => { uninstall?.(); uninstall = undefined; if (component) void unmount(component); component = undefined; resetUi(); localStorage.clear(); vi.restoreAllMocks(); });

describe('review client token and dev session', () => {
  it('P7 dev token is memory-only and removed from the page URL', () => {
    // Synthetic canary, never a real credential.
    const canary = 'REVIEW_SYNTHETIC_CANARY';
    history.replaceState({}, '', `/?token=${canary}`);
    expect(devEngine().token).toBe(canary);
    expect.soft(localStorage.getItem('noplayout.devToken')).toBeNull();
    expect.soft(location.search).not.toContain(canary);
  });
  it('P8 browser session must not stay starting after a live events socket', async () => {
    localStorage.setItem('noplayout.devToken', 'REVIEW_SYNTHETIC_CANARY');
    const status = await engineStatus();
    resetStore();
    store.health = { engine: { state: 'running', version: '0', pid: 1, uptime_ms: 0 } } as never;
    store.link = 'live';
    store.engine.state = engineStateOf(status);
    component = mount(TopBar, { target: document.body }); flushSync();
    expect(document.querySelector('[data-testid="engine-line"]')).toBeNull();
  });
});

describe('review keyboard integration', () => {
  it('P15 Esc in a field leaves the field without also closing Settings', () => {
    location.hash = '#/settings/outputs';
    component = mount(Page, { target: document.body, props: { title: 'Settings' } }); flushSync();
    const input = document.createElement('input'); document.querySelector('.content')!.append(input); input.focus();
    uninstall = install(window, {
      bindings: DEFAULT_BINDINGS, layout: 'standard', context: () => ({ screen: 'settings', dialogOpen: false, fieldFocused: isFieldElement(document.activeElement) }),
      onKey: (r, e) => dispatchKey(r, e, { actions: {}, topDialog: () => null, closeDialog: () => {}, blurActive: () => (document.activeElement as HTMLElement)?.blur() }),
    });
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }));
    expect(document.activeElement).not.toBe(input);
    expect(location.hash).toBe('#/settings/outputs');
  });
  it('P9 Ctrl+Space dispatches TAKE exactly once in a text field without inserting text', () => {
    const input = document.createElement('input'); document.body.append(input); input.focus();
    const received: unknown[] = [];
    uninstall = install(window, { bindings: DEFAULT_BINDINGS, layout: 'standard', context: () => ({ screen: 'playout', dialogOpen: false, fieldFocused: isFieldElement(document.activeElement) }), onKey: r => received.push(r) });
    const key = new KeyboardEvent('keydown', { code: 'Space', ctrlKey: true, bubbles: true, cancelable: true });
    input.dispatchEvent(key);
    expect(received).toEqual([{ kind: 'action', action: 'take', source: 'alternate' }]);
    expect(key.defaultPrevented).toBe(true);
    expect(input.value).toBe('');
  });
  it('P10 Ctrl+Enter sends pending changes while editing a field', () => {
    expect(resolve('Ctrl+Enter', { screen: 'playout', dialogOpen: false, fieldFocused: true }, { bindings: DEFAULT_BINDINGS, layout: 'standard' })).toMatchObject({ kind: 'action', action: 'sendPending' });
  });
  it('P11 opening a dialog moves focus into it so Enter presses its default', async () => {
    const trigger = document.createElement('button'); trigger.textContent = 'Open'; document.body.append(trigger); trigger.focus();
    component = mount(Dialogs, { target: document.body }); flushSync();
    uninstall = install(window, {
      bindings: DEFAULT_BINDINGS, layout: 'standard', context: () => ({ screen: 'playout', dialogOpen: ui.dialogs.length > 0, fieldFocused: isFieldElement(document.activeElement) }),
      onKey: (r, e) => dispatchKey(r, e, { actions: {}, topDialog: () => ui.dialogs[0] ?? null, closeDialog: (id, button) => closeDialog(id, { button }), blurActive: () => (document.activeElement as HTMLElement)?.blur() }),
    });
    const done = vi.fn();
    void openDialog({ title: 'New show', input: { label: 'Name', value: 'Untitled show' }, buttons: [{ id: 'cancel', label: 'Cancel' }, { id: 'create', label: 'Create', isDefault: true }], cancelId: 'cancel' }).then(done);
    flushSync(); await Promise.resolve();
    document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
    flushSync(); await Promise.resolve();
    expect(done).toHaveBeenCalledWith({ button: 'create', value: 'Untitled show' });
    expect(document.activeElement).toBe(trigger);
  });
  it('focuses a non-input default, traps Tab in both directions and blocks Ctrl+Enter', async () => {
    const trigger = document.createElement('button'); document.body.append(trigger); trigger.focus();
    component = mount(Dialogs, { target: document.body }); flushSync();
    const done = vi.fn();
    void openDialog({ title: 'Question', buttons: [{ id: 'cancel', label: 'Cancel' }, { id: 'ok', label: 'OK', isDefault: true }], cancelId: 'cancel' }).then(done);
    flushSync(); await Promise.resolve();
    const cancel = document.querySelector('[data-testid="dialog-button-cancel"]') as HTMLButtonElement;
    const ok = document.querySelector('[data-testid="dialog-button-ok"]') as HTMLButtonElement;
    expect(document.activeElement).toBe(ok);
    const press = (key: string, extra: KeyboardEventInit = {}) => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, code: key, bubbles: true, cancelable: true, ...extra }));
    press('Enter', { ctrlKey: true }); await Promise.resolve(); expect(done).not.toHaveBeenCalled();
    press('Tab'); expect(document.activeElement).toBe(cancel);
    press('Tab', { shiftKey: true }); expect(document.activeElement).toBe(ok);
    trigger.focus(); expect(document.activeElement).toBe(ok);
    press('Enter'); flushSync(); await Promise.resolve();
    expect(done).toHaveBeenCalledWith({ button: 'ok', value: undefined });
    expect(document.activeElement).toBe(trigger);
  });
  it('a consumed modal Escape does not close the underlying Settings page', async () => {
    location.hash = '#/settings/outputs';
    component = mount(Page, { target: document.body, props: { title: 'Settings' } });
    const dialogs = mount(Dialogs, { target: document.body }); flushSync();
    try {
      uninstall = install(window, { bindings: DEFAULT_BINDINGS, layout: 'standard', context: () => ({ screen: 'settings', dialogOpen: ui.dialogs.length > 0, fieldFocused: isFieldElement(document.activeElement) }), onKey: (r, e) => dispatchKey(r, e, { actions: {}, topDialog: () => ui.dialogs[0] ?? null, closeDialog: (id, button) => closeDialog(id, { button }), blurActive: () => (document.activeElement as HTMLElement)?.blur() }) });
      void openDialog({ title: 'Question', buttons: [{ id: 'cancel', label: 'Cancel', isDefault: true }], cancelId: 'cancel' });
      flushSync(); await Promise.resolve();
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }));
      flushSync(); expect(ui.dialogs).toHaveLength(0); expect(location.hash).toBe('#/settings/outputs');
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }));
      expect(location.hash).toBe('#/playout');
    } finally { void unmount(dialogs); }
  });
});
