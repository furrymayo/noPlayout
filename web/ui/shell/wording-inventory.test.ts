// @vitest-environment happy-dom
// W13: compare the mounted shell, not component source strings.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { closeDialog, resetUi, toast, ui } from '../lib/ui.svelte.ts';
import { shell as W } from '../wording/shell.ts';
import { mediaW as MW } from '../wording/media.ts';
import Dialogs from './Dialogs.svelte';
import TopBar from './TopBar.svelte';
import Toasts from './Toasts.svelte';
const mounted: ReturnType<typeof mount>[] = [];
const settle = async () => { for (let n = 0; n < 30; n++) await Promise.resolve(); flushSync(); };
beforeEach(() => { resetStore(); resetUi(); resetApi(); document.body.innerHTML = ''; });
afterEach(async () => {
  if (ui.dialogs[0]) closeDialog(ui.dialogs[0].id, { button: 'cancel' });
  for (const instance of mounted.splice(0)) await unmount(instance);
  resetApi(); resetStore(); resetUi();
});
it('shell count and accessibility words come from the wording inventory', () => {
  store.engine.state = 'running';
  mounted.push(mount(TopBar, { target: document.body }), mount(Toasts, { target: document.body }));
  toast(W.DIAGNOSTICS_COPIED); flushSync();
  expect(document.querySelector('.modes')?.getAttribute('aria-label')).toBe(W.MODE_LABEL);
  expect(document.querySelector('.gear-button')?.getAttribute('aria-label')).toBe(W.GEAR_MENU_LABEL);
  expect(document.querySelector('[data-testid="toast"] .text > div')?.textContent).toBe(W.DIAGNOSTICS_COPIED);
  const dismiss = document.querySelector<HTMLButtonElement>('[data-testid="toast"] .close')!;
  expect(dismiss.getAttribute('aria-label')).toBe(W.TOAST_DISMISS);
  dismiss.click(); flushSync(); expect(document.querySelector('[data-testid="toast"]')).toBeNull();
});
it.each([1, 2])('show menu renders the inventory count sentence for %s graphics', async count => {
  store.engine.state = 'running';
  store.settings.document = { channels: [{ id: '1', name: 'Main' }], ui: { clock24h: true } } as never;
  store.playout = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 'current', name: 'Current', revision: 1 }, selected: null, tally: [],
    channels: { '1': { renderer: 'active', onAir: Array.from({ length: count }, (_, i) => ({ takeSeq: i + 1, layer: i + 1, instanceId: `instance-${i}`, generation: 1, label: 'Graphic', graphicName: 'Graphic', phase: 'loaded', step: 0, stepCount: 1, atEnd: false, journalLen: 0 })) } }, pending: {}, autosave: { state: 'saved' } };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async url => new Response(JSON.stringify(String(url).endsWith('/shows')
    ? { shows: [{ id: 'next', name: 'Next' }] } : { title: 'Clear before opening.', kind: 'conflict' }), {
    status: String(url).endsWith('/shows') ? 200 : 409, headers: { 'content-type': 'application/json' },
  })) });
  mounted.push(mount(TopBar, { target: document.body }), mount(Dialogs, { target: document.body })); flushSync();
  document.querySelector<HTMLButtonElement>('[data-testid="show-menu-button"]')!.click(); await settle();
  const checkImages = [...document.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find(b => b.textContent?.trim() === MW.CHECK_ALL)!;
  expect(checkImages.disabled).toBe(true);
  expect(checkImages.title).toBe(MW.NO_IMAGES);
  document.querySelector<HTMLButtonElement>('.show-row')!.click(); await settle();
  expect(document.querySelector('[data-testid="dialog"]')?.textContent).toContain(W.ON_AIR_COUNT(count, ['Main']));
  expect(document.querySelector('[data-testid="dialog"] h2')?.textContent).toBe(W.ON_AIR_TITLE);
});
