// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetEpoch, resetStore, store } from '../lib/store.svelte.ts';
import { closeDialog, currentDialog, resetUi, ui } from '../lib/ui.svelte.ts';
import { cleanStatus, onAirEntry, snapshot, twoChannels } from './fixtures.ts';
import Settings from './Settings.svelte';
import ApplyBar from './ApplyBar.svelte';
import OutcomeBar from './OutcomeBar.svelte';

let instance: ReturnType<typeof mount>;
let saved = twoChannels();
let rev = 1;
let conflict = false;
const requests: { path: string; method: string; body: unknown; match: string | null }[] = [];
const settle = async () => { await new Promise((r) => setTimeout(r, 0)); flushSync(); };
const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === label)!;
const click = async (label: string) => { button(label).click(); await settle(); };
const start = (section: 'outputs' | 'remote' | 'general' | 'hotkeys' = 'outputs') => {
  instance = mount(Settings, { target: document.body, props: { section } }); flushSync();
};
beforeEach(() => {
  document.body.innerHTML = ''; resetStore(); resetUi(); requests.length = 0; saved = twoChannels(); rev = 1; conflict = false;
  store.settings = { document: saved, rev, status: cleanStatus() };
  store.playout = snapshot({ channels: { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [onAirEntry()] } } });
  configureApi({ origin: () => 'http://localhost', token: () => store.engine.token, fetch: vi.fn(async (url, opts) => {
    const method = opts?.method ?? 'GET';
    const body = opts?.body ? JSON.parse(String(opts.body)) : null;
    requests.push({ path: String(url), method, body, match: new Headers(opts?.headers).get('if-match') });
    if (String(url).endsWith('/token/rotate')) return Response.json({ token: 'test-key-returned-once' });
    if (method === 'PUT') {
      if (conflict) { conflict = false; return Response.json({ title: 'Settings changed', detail: 'Changed elsewhere', status: 409 }, { status: 409 }); }
      saved = body; rev++; return Response.json({ rev, warnings: [] });
    }
    return Response.json({ document: saved, rev, status: cleanStatus() });
  }) });
});
afterEach(() => { if (instance) unmount(instance); resetStore(); resetApi(); resetUi(); });
it.each([false, true])('General previews follow engine effective=%s and persist a boolean override', async (effective) => {
  store.health = { engine: { state: 'running', previewMonitorsEffective: effective, previewMonitorsAutomatic: true } } as never;
  start('general');
  const input = document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!;
  expect(input.checked).toBe(effective);
  expect(input.closest('details')).toBeNull();
  expect(document.body.textContent?.includes('Off by default on every computer for now, to keep air running smoothly.')).toBe(!effective);
  // Usopp t_0b5dd061 B: the warning shows only while previews are on by hand (not automatic).
  expect(document.querySelector('[data-testid=preview-monitors-manual-on]')).toBeNull();
  input.click(); flushSync();
  expect(input.checked).toBe(!effective);
  expect(document.body.textContent).not.toContain('Off by default on every computer');
  // An unsaved switch-on is only a draft: Health still says previews are off, so no "On by your choice" yet
  // (PR #24 review F1). Switching off from automatic-on shows nothing either.
  expect(document.querySelector('[data-testid=preview-monitors-manual-on]')).toBeNull();
  await click('Apply');
  expect(saved.ui.previewMonitors).toBe(!effective);
  expect(ui.dialogs).toHaveLength(0);
  expect(requests.filter((r) => r.method === 'PUT')).toHaveLength(1);
});
it('General shows the effective off state even when a saved override says on', () => {
  saved.ui.previewMonitors = true;
  store.health = { engine: { state: 'running', previewMonitorsEffective: false, previewMonitorsAutomatic: false } } as never;
  start('general');
  expect(document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!.checked).toBe(false);
  expect(document.body.textContent).not.toContain('Off by default on every computer');
  // Forced off by the engine: no "On by your choice" beside an unticked box.
  expect(document.querySelector('[data-testid=preview-monitors-manual-on]')).toBeNull();
});
// PR #24 review F1: the manual-on hint states a running fact, so it needs the saved override to be true AND
// Health to report previews effective. The checkbox itself stays draft-aware.
const manualOn = () => document.querySelector('[data-testid=preview-monitors-manual-on]');
const health = (effective: boolean, automatic: boolean) => {
  store.health = { engine: { state: 'running', previewMonitorsEffective: effective, previewMonitorsAutomatic: automatic } } as never;
};
it.each([false, null])('manual-on hint stays absent after an unsaved switch-on from saved %s while Health says off', (savedValue) => {
  saved.ui.previewMonitors = savedValue;
  health(false, savedValue === null);
  start('general');
  const input = document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!;
  expect(input.checked).toBe(false);
  expect(manualOn()).toBeNull();
  input.click(); flushSync();
  expect(input.checked).toBe(true);
  expect(store.health?.engine.previewMonitorsEffective).toBe(false);
  expect(manualOn()).toBeNull();
  expect(button('Apply').disabled).toBe(false);
});
it('manual-on hint stays absent when a saved true is forced off, even after re-ticking the draft', () => {
  saved.ui.previewMonitors = true;
  health(false, false);
  start('general');
  const input = document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!;
  expect(input.checked).toBe(false);
  input.click(); flushSync(); // draft true equals saved true: still forced off by the engine
  expect(store.health?.engine.previewMonitorsEffective).toBe(false);
  expect(manualOn()).toBeNull();
});
it.each([false, true])('manual-on hint stays absent without a Health answer (saved %s)', (savedValue) => {
  saved.ui.previewMonitors = savedValue;
  expect(store.health).toBeNull();
  start('general');
  expect(manualOn()).toBeNull();
  const input = document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!;
  if (!savedValue) { input.click(); flushSync(); expect(input.checked).toBe(true); }
  expect(manualOn()).toBeNull();
});
it('manual-on hint shows the approved text only for a saved true that Health reports effective', () => {
  saved.ui.previewMonitors = true;
  health(true, false);
  start('general');
  expect(document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!.checked).toBe(true);
  expect(manualOn()?.textContent).toBe('On by your choice. Previews can slow air output.');
  expect(document.body.textContent).not.toContain('Off by default on every computer');
});
it('manual-on hint stays absent when previews are effective automatically (saved null)', () => {
  saved.ui.previewMonitors = null;
  health(true, true);
  start('general');
  expect(document.querySelector<HTMLInputElement>('[data-testid=preview-monitors]')!.checked).toBe(true);
  expect(manualOn()).toBeNull();
  expect(document.body.textContent).not.toContain('Off by default on every computer');
});
it('manual-on hint follows live Health: effective false -> true -> false', () => {
  saved.ui.previewMonitors = true;
  health(false, false);
  start('general');
  expect(manualOn()).toBeNull();
  health(true, false); flushSync();
  expect(manualOn()?.textContent).toBe('On by your choice. Previews can slow air output.');
  health(false, false); flushSync();
  expect(manualOn()).toBeNull();
});
it('channel format and layers stay editable in Advanced with NDI turned off', async () => {
  start('outputs');
  const card = document.querySelector('[data-testid=outputs-card-1]')!;
  card.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); flushSync();
  const advanced = card.querySelector<HTMLButtonElement>('[aria-expanded]');
  expect(advanced).not.toBeNull(); advanced!.click(); flushSync();
  expect(card.textContent).toContain('Format for this channel'); expect(card.textContent).toContain('Layers');
});
it('removes an on-air channel on Apply without any dialog, one PUT and the original If-Match', async () => {
  start(); await click('Remove channel');
  expect(ui.dialogs).toHaveLength(0);
  expect(requests).toHaveLength(0);
  await click('Apply');
  expect(ui.dialogs).toHaveLength(0);
  expect(saved.channels.map((c) => c.id)).toEqual(['1']);
  expect(requests.filter((r) => r.method === 'PUT')).toEqual([expect.objectContaining({ match: '"1"' })]);
  expect(button('Apply').disabled).toBe(true);
});
it('keeps a settings draft across section changes; Discard restores the saved document', async () => {
  start('general'); const input = document.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  input.click(); flushSync(); expect(button('Apply').disabled).toBe(false);
  await click('Outputs'); await click('General');
  expect(document.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(false);
  await click('Discard'); expect(document.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(true);
});
it('an engine epoch change invalidates the old draft and If-Match before new settings arrive', async () => {
  start('general'); document.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); flushSync();
  expect(button('Apply').disabled).toBe(false);
  resetEpoch('new-test-epoch'); flushSync(); expect(button('Apply').disabled).toBe(true);
  store.settings = { document: twoChannels(), rev: 9, status: cleanStatus() }; flushSync();
  expect(document.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(true);
  expect(button('Apply').disabled).toBe(true);
});
it('409 reload keeps only my edits on top of fresh settings', async () => {
  start('general'); document.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); flushSync();
  conflict = true; await click('Apply');
  saved.ui.clock24h = false; rev = 2;
  await click('Reload and keep my 1 change'); await click('Apply');
  expect(saved.ui.openLastShow).toBe(false); expect(saved.ui.clock24h).toBe(false);
  expect(requests.filter((r) => r.method === 'PUT')[1]!.match).toBe('"2"');
});
it('rotation asks before POST, changes the session token, never toasts it, clears the result on Done', async () => {
  start('remote'); await click('Change access key…');
  expect(requests).toHaveLength(0);
  const confirm = currentDialog()!;
  expect([confirm.title, ...(confirm.body ?? [])].join(' ')).toBe("Change the access key? The old key stops working at once. Anything on this computer that uses it, such as Companion or a script, can't control noPlayout until you give it the new key. noPlayout's own windows switch over by themselves. Nothing on air changes.");
  // W6: the confirming button repeats the verb and names the object; Cancel is the default.
  expect(confirm.buttons?.map((b) => b.label)).toEqual(['Cancel', 'Change access key']);
  closeDialog(confirm.id, { button: 'rotate' }); await settle();
  expect(requests.filter((r) => r.path.endsWith('/token/rotate'))).toHaveLength(1);
  expect(store.engine.token).toBe('test-key-returned-once');
  expect(document.body.textContent).toContain("New access key: test-key-returned-once. Copy it now and paste it into Companion or any script on this computer that used the old key. noPlayout doesn't show it again.");
  expect(ui.toasts.some((t) => t.text.includes('test-key'))).toBe(false);
  await click('Done'); expect(document.body.textContent).not.toContain('test-key-returned-once');
});
it('rotation Cancel sends nothing', async () => {
  start('remote'); await click('Change access key…'); const d = currentDialog()!;
  closeDialog(d.id, { button: 'cancel' }); await settle(); expect(requests).toHaveLength(0);
});
it('ApplyBar disables invalid/busy/unchanged drafts and emits Apply/Discard', () => {
  const apply = vi.fn(); const discard = vi.fn();
  instance = mount(ApplyBar, { target: document.body, props: { changes: 2, errors: 1, busy: false, onapply: apply, ondiscard: discard } }); flushSync();
  expect(document.body.textContent).toContain('2 changes'); expect(document.body.textContent).toContain('Fix 1 error to apply');
  expect(button('Apply').disabled).toBe(true); button('Discard').click(); expect(discard).toHaveBeenCalledOnce(); expect(apply).not.toHaveBeenCalled();
});
it('captures a hotkey conflict inline, then a free chord as a draft; Esc remains capturable', async () => {
  start('hotkeys'); document.querySelector<HTMLButtonElement>('[data-action=take]')!.click(); flushSync();
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', code: 'ArrowRight', bubbles: true, cancelable: true })); flushSync();
  expect(document.body.textContent).toContain('→ is already NEXT STEP');
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 't', code: 'KeyT', bubbles: true, cancelable: true })); flushSync();
  expect(requests).toHaveLength(0); await click('Apply'); expect(saved.hotkeys.bindings.take).toEqual(['KeyT']);
  document.querySelector<HTMLButtonElement>('[data-action=out]')!.click(); flushSync();
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true })); flushSync();
  expect(document.body.textContent).not.toContain('Press the new key'); expect(ui.dialogs).toHaveLength(0);
});
it('port-in-use expands Advanced and Use stages the suggested port, not a live write', async () => {
  store.health = { engine: { state: 'running', version: 'test', pid: 1, uptime_ms: 0 }, renderer: { state: 'ok', pid: null, version: null, cef_version: null, chromium_version: null, paints: null, detail: null }, output: { state: 'ok', pid: null, version: null, cef_version: null, chromium_version: null, paints: null, detail: null }, listener: { state: 'failed', port: 8686, scope: 'anyone', reason: 'Port 8686 is already used by another program.', suggestedPort: 8690 } };
  start('remote'); expect(document.querySelector<HTMLInputElement>('[data-testid=api-port]')?.value).toBe('8686');
  await click('Use 8690'); expect(requests).toHaveLength(0); await click('Apply'); expect(saved.server.port).toBe(8690);
});
it.each([1, 2, 3, 8] as const)('OutcomeBar renders failure row %s with the right recovery action', (row) => {
  instance = mount(OutcomeBar, { target: document.body, props: { outcome: { kind: 'failed', row, message: 'Plain engine message', step: null, degraded: [] }, changes: 2, onreload: vi.fn(), ondiscard: vi.fn(), onreapply: vi.fn(), onfolder: vi.fn() } }); flushSync();
  expect(document.querySelector('[role=alert]')?.textContent).toContain('Plain engine message');
  expect(document.body.textContent).toContain(row === 2 ? 'Open folder' : row === 8 ? 'Reapply saved settings' : 'Details');
});
