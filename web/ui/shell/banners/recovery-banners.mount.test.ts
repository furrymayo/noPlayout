// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { resetUi, ui, closeDialog } from '../../lib/ui.svelte.ts';
import type { SettingsStatus } from '../../lib/types.ts';
import Banners from './Banners.svelte';
import { bannersFor } from './banners.ts';
const clean: SettingsStatus = { harnessMode: false, loadedFrom: 'defaults', rejected: [], migrated: null, newerVersionHeld: false, degraded: [], warnings: [] };
let mounted: ReturnType<typeof mount> | undefined;
beforeEach(() => { resetApi(); resetStore(); resetUi(); document.body.innerHTML = ''; });
afterEach(() => { if (mounted) void unmount(mounted); mounted = undefined; resetApi(); resetStore(); resetUi(); });
it('P16 rejected settings falling back to defaults must not claim last-good settings are running', () => {
  const banners = bannersFor({ ...clean, rejected: [{ file: 'settings.json', reason: 'Invalid settings', at: '' }] }, { dismissedRejected: false });
  expect(banners[0]?.text).not.toContain('loaded your last good settings');
  expect(banners[0]?.text).toContain('loaded the default settings');
});
it('P17 Reapply must expose successful-commit durability warnings, not plain success only', async () => {
  store.settings.status = { ...clean, degraded: [{ channelId: '2', step: 'channel 2 ndi', error: 'Could not start the sender.', undoError: 'Could not restore the sender.' }] };
  configureApi({ origin: () => 'http://engine', fetch: (async () => new Response(JSON.stringify({ rev: 9, warnings: [{ kind: 'lastGood', message: "Settings applied. The backup copy couldn't be updated." }] }), { headers: { 'content-type': 'application/json' } })) as typeof fetch });
  mounted = mount(Banners, { target: document.body }); flushSync();
  (document.querySelector('[data-testid="banner-degraded"] button') as HTMLButtonElement).click();
  for (let i = 0; i < 20; i++) await Promise.resolve();
  expect(ui.toasts.some(t => t.tone === 'warn' && t.text.includes('backup'))).toBe(true);
});
it.each(['reapply', 'replace-newer'])('P17 %s preserves both committed durability warnings', async (entry) => {
  store.settings.status = { ...clean, newerVersionHeld: entry === 'replace-newer', degraded: entry === 'reapply' ? [{ channelId: null, step: 'ndi', error: 'Failed.', undoError: '' }] : [] };
  const messages = ["Settings applied. The disk didn't confirm the save: after a power cut the previous settings may come back. noPlayout keeps retrying.", "Settings applied. The backup copy (last good settings) couldn't be updated; noPlayout tries again next time."];
  configureApi({ origin: () => 'http://engine', fetch: (async () => new Response(JSON.stringify({ rev: 9, warnings: [{ kind: 'dirFsync', message: messages[0] }, { kind: 'lastGood', message: messages[1] }] }), { headers: { 'content-type': 'application/json' } })) as typeof fetch });
  mounted = mount(Banners, { target: document.body }); flushSync();
  (document.querySelector(`[data-testid="banner-${entry === 'reapply' ? 'degraded' : 'newer'}"] button`) as HTMLButtonElement).click();
  if (entry === 'replace-newer') { flushSync(); closeDialog(ui.dialogs[0]!.id, { button: 'replace' }); }
  for (let i = 0; i < 20; i++) await Promise.resolve();
  expect(ui.toasts.map(t => [t.tone, t.text])).toEqual(messages.map(message => ['warn', message]));
});
