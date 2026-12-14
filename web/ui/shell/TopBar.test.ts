// @vitest-environment happy-dom
// ADR 0131: the top bar mounted under happy-dom: show name, one light per channel with its
// red reason, the ⚙ menu entries, the clock in 24 h / 12 h, and the engine states.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { resetApi } from '../lib/api.ts';
import { linkInfo } from '../lib/session.svelte.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { resetUi } from '../lib/ui.svelte.ts';
import TopBar from './TopBar.svelte';

const fixed = () => new Date(2026, 11, 6, 14, 32, 7);
let instance: ReturnType<typeof mount> | null = null;

function show() {
  instance = mount(TopBar, { target: document.body, props: { now: fixed } });
  flushSync();
}

function settings(clock24h: boolean) {
  store.settings.document = {
    channels: [
      { id: '1', name: 'Main' },
      { id: '2', name: 'Video Board' },
    ],
    ui: { clock24h },
    hotkeys: { layout: 'standard', bindings: {}, inEditMode: false },
  } as never;
}

beforeEach(() => {
  resetStore();
  resetUi();
  resetApi();
  linkInfo.reason = 'ok';
  document.body.innerHTML = '';
});
afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('TopBar', () => {
  it('shows the mode, the show name, the clock and the ⚙ menu entries', () => {
    settings(true);
    store.playout = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Home vs Away', revision: 1 }, selected: null, tally: [], channels: {}, pending: {}, autosave: { state: 'saved' } };
    store.engine.state = 'running';
    show();
    const bar = document.querySelector('[data-testid="topbar"]') as HTMLElement;
    expect(bar.textContent).toContain('PLAYOUT');
    expect(bar.querySelector('[data-testid="mode-edit"]')?.textContent).toBe('EDIT');
    (bar.querySelector('[data-testid="mode-edit"]') as HTMLButtonElement).click();
    expect(location.hash).toBe('#/edit');
    expect(bar.querySelector('[data-testid="show-menu-button"]')?.textContent).toContain('Home vs Away');
    expect(bar.querySelector('[data-testid="clock"]')?.textContent).toBe('14:32:07');
    expect(bar.querySelector('[data-testid="engine-line"]')).toBeNull();
    (bar.querySelector('.gear-button') as HTMLButtonElement).click();
    flushSync();
    const items = [...bar.querySelectorAll('[data-testid="gear-menu"] [role="menuitem"]')].map((b) => b.textContent);
    expect(items).toEqual(['Settings', 'Data sources', 'Health', 'Output setup…', 'Copy diagnostics', 'About']);
    (bar.querySelectorAll('[data-testid="gear-menu"] [role="menuitem"]')[1] as HTMLButtonElement).click();
    expect(location.hash).toBe('#/datasources');
  });

  it('12 h clock from settings', () => {
    settings(false);
    show();
    expect(document.querySelector('[data-testid="clock"]')?.textContent).toBe('2:32:07 PM');
  });

  it('one light per channel; a red one carries its reason', () => {
    settings(true);
    store.health = {
      engine: { state: 'running', version: '0', pid: 1, uptime_ms: 0 },
      renderer: { state: 'ok', pid: 1, version: null, cef_version: null, chromium_version: null, paints: null, detail: null },
      output: { state: 'ok', pid: 1, version: null, cef_version: null, chromium_version: null, paints: null, detail: null },
      ndi: { runtime: { state: 'missing', version: null, searched: [], detail: null, install_url: null } },
      channels: [
        { id: '1', name: 'Main', format: { width: 1, height: 1, rate_num: 1, rate_den: 1, label: 'x' }, frames: { rate_fps: 0, nominal_fps: 0, dropped: 0, duplicated: 0, last_drop_utc_ms: null, submit_blocked: 0, pair_partial: 0 }, ndi: { enabled: true, layout: 'fill_alpha', fill_type: null, senders: [{ name: 'NOPLAYOUT Main', kind: 'fill_alpha', state: 'off', receivers: 0, detail: null }] }, test_pattern: false },
        { id: '2', name: 'Video Board', format: { width: 1, height: 1, rate_num: 1, rate_den: 1, label: 'x' }, frames: { rate_fps: 0, nominal_fps: 0, dropped: 0, duplicated: 0, last_drop_utc_ms: null, submit_blocked: 0, pair_partial: 0 }, ndi: { enabled: false, layout: null, fill_type: null, senders: [] }, test_pattern: false },
      ],
    };
    show();
    const lights = [...document.querySelectorAll('[data-testid^="light-"]')];
    expect(lights.map((l) => l.getAttribute('data-tone'))).toEqual(['error', 'off']);
    expect(lights[0]?.textContent).toContain('Main · NDI Runtime not installed');
    expect(lights[0]?.getAttribute('title')).toContain('NDI  NOPLAYOUT Main · Starting…');
    const output = document.querySelector('[data-testid="output-hover-1"] [data-output]');
    expect(output?.textContent).toContain('NDI  NOPLAYOUT Main');
    expect(output?.querySelector('.light')?.getAttribute('data-tone')).toBe('off');
    expect(output?.textContent).toContain('Starting…');
    expect((lights[0] as HTMLButtonElement).getAttribute('aria-describedby')).toBe('output-hover-1');
    (lights[0] as HTMLButtonElement).click();
    expect(location.hash).toBe('#/health');
  });

  it.each([
    ['starting', 'ok', 'noPlayout is starting…'],
    ['stopped', 'ok', 'noPlayout has stopped. Restart it to continue.'],
    ['attachedNoToken', 'ok', "noPlayout is already open in another window. Use that window: this one can't control playout."],
    ['unreachable', 'ok', '● ! Playout engine not answering · retrying'],
    ['running', 'stale', '● ! Playout engine not answering · retrying'],
  ] as const)('engine state %s / link %s', (engine, link, text) => {
    settings(true);
    store.engine.state = engine;
    if (link === 'stale') store.link = 'stale';
    show();
    expect(document.querySelector('[data-testid="engine-line"]')?.textContent).toBe(text);
  });

  it('a connect that found the engine still starting reads as starting', () => {
    settings(true);
    store.engine.state = 'running';
    store.link = 'connecting';
    linkInfo.reason = 'starting';
    show();
    expect(document.querySelector('[data-testid="engine-line"]')?.textContent).toBe('noPlayout is starting…');
  });
});
