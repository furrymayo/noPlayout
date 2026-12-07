// @vitest-environment happy-dom
// ADR 0131: the banners mounted under happy-dom: rejected (dismiss), newer version (confirm →
// POST replace-newer with If-Match), degraded (Reapply → POST reapply → "Settings applied"),
// the migrated toast once. (Named `.mount.test.ts`: `banners.test.ts` is the pure derivation
// and the repo must stay usable on case-insensitive filesystems.)
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import type { SettingsStatus } from '../../lib/types.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import Banners from './Banners.svelte';

const clean: SettingsStatus = { harnessMode: false, loadedFrom: 'settings', rejected: [], migrated: null, newerVersionHeld: false, degraded: [], warnings: [] };
let instance: ReturnType<typeof mount> | null = null;

function show() {
  instance = mount(Banners, { target: document.body });
  flushSync();
}

function fetchStub() {
  const calls: { url: string; init: RequestInit }[] = [];
  configureApi({
    origin: () => 'http://e',
    token: () => 't',
    fetch: (async (url: string | URL | Request, init?: RequestInit) => {
      calls.push({ url: String(url), init: init ?? {} });
      return new Response(JSON.stringify({ rev: 9, warnings: [] }), { status: 200, headers: { 'content-type': 'application/json' } });
    }) as typeof fetch,
  });
  return calls;
}

const tick = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  resetStore();
  resetUi();
  resetApi();
  document.body.innerHTML = '';
});
afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('Banners', () => {
  it('rejected: text, Open Settings, Details, Dismiss', () => {
    store.settings.status = { ...clean, loadedFrom: 'lastGood', rejected: [{ file: 'settings.json', reason: 'Video Board → NDI source name was empty', at: 'x' }] };
    show();
    const b = document.querySelector('[data-testid="banner-rejected"]') as HTMLElement;
    expect(b.textContent).toContain("Some settings couldn't be used, so noPlayout loaded your last good settings. Rejected: Video Board → NDI source name was empty.");
    expect(b.textContent).not.toContain('settings.json');
    const buttons = [...b.querySelectorAll('button')].map((x) => x.textContent);
    expect(buttons).toEqual(['Open Settings', 'Details', 'Dismiss']);
    (b.querySelectorAll('button')[2] as HTMLButtonElement).click();
    flushSync();
    expect(document.querySelector('[data-testid="banner-rejected"]')).toBeNull();
  });

  it('newer version: Replace settings… asks, then posts replace-newer with If-Match', async () => {
    const calls = fetchStub();
    store.settings.status = { ...clean, newerVersionHeld: true };
    store.settings.rev = 41;
    show();
    const b = document.querySelector('[data-testid="banner-newer"]') as HTMLElement;
    expect(b.textContent).toContain('These settings were written by a newer noPlayout.');
    (b.querySelector('button') as HTMLButtonElement).click();
    flushSync();
    expect(ui.dialogs[0]?.title).toBe('Replace settings written by a newer noPlayout?');
    expect(ui.dialogs[0]?.buttons.find((x) => x.isDefault)?.label).toBe('Cancel');
    ui.dialogs[0]?.resolve({ button: 'replace' });
    ui.dialogs.splice(0);
    await tick();
    await tick();
    expect(calls[0]?.url).toBe('http://e/api/v1/settings/replace-newer');
    expect((calls[0]?.init.headers as Record<string, string>)['if-match']).toBe('"41"');
    expect(ui.toasts[0]?.text).toBe('Settings applied');
  });

  it('degraded: red banner with the engine sentences; Reapply posts and toasts', async () => {
    const calls = fetchStub();
    store.settings.status = { ...clean, degraded: [{ channelId: '2', step: 'channel 2 ndi', error: "Changing Video Board's NDI mode failed. Main is running normally.", undoError: 'in use' }] };
    show();
    const b = document.querySelector('[data-testid="banner-degraded"]') as HTMLElement;
    expect(b.classList.contains('error')).toBe(true);
    expect(b.textContent).toContain('Settings not fully applied.');
    expect(b.textContent).toContain("Changing Video Board's NDI mode failed. Main is running normally. Your saved settings didn't change.");
    const buttons = [...b.querySelectorAll('button')].map((x) => x.textContent);
    expect(buttons).toEqual(['Reapply saved settings', 'Open Settings', 'Details']);
    (b.querySelector('button') as HTMLButtonElement).click();
    await tick();
    await tick();
    expect(calls[0]?.url).toBe('http://e/api/v1/settings/reapply');
    expect(ui.toasts[0]?.text).toBe('Settings applied');
  });

  it('migrated: one toast with Show backup', () => {
    store.settings.status = { ...clean, migrated: { fromVersion: 1, backupFile: 'settings.v1.json' } };
    store.health = { engine: { state: 'running', version: '1.1', pid: 1, uptime_ms: 0 } } as never;
    show();
    expect(ui.toasts).toHaveLength(1);
    expect(ui.toasts[0]?.text).toBe('Settings updated for noPlayout 1.1. A backup of the old file was kept.');
    expect(ui.toasts[0]?.action?.label).toBe('Show backup');
    store.settings.status = { ...clean, migrated: { fromVersion: 1, backupFile: 'settings.v1.json' } };
    flushSync();
    expect(ui.toasts).toHaveLength(1);
  });

  it('nothing for a clean status', () => {
    store.settings.status = clean;
    show();
    expect(document.querySelectorAll('[data-testid^="banner-"]')).toHaveLength(0);
  });
});
