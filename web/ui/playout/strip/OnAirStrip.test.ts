// @vitest-environment happy-dom
// ADR 0131: the On-air strip mounted under happy-dom: chips by layer with their notes and
// pinned actions, the note card, the standby light with its hover card, the NDI line, the
// renderer-restarting badge, [■] = OUT by layer selector, and D-054: no key or click path
// here ever opens a confirmation dialog (TAKE/OUT/CLEAR trust the operator).
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { transportStatus } from '../../lib/transport-status.svelte.ts';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import type { ChannelHealthView, OnAirEntry, Show } from '../../lib/types.ts';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import { forget, manifests } from '../data/manifests.svelte.ts';
import { resetTab } from '../monitors/channel.svelte.ts';
import { resetTransport } from '../actions.ts';
import OnAirStrip from './OnAirStrip.svelte';

const T0 = Date.UTC(2026, 11, 6, 14, 52, 30);
let instance: ReturnType<typeof mount> | null = null;
let requests: { url: string; method: string; body: unknown }[] = [];

const entry = (over: Partial<OnAirEntry> = {}): OnAirEntry => ({
  takeSeq: 1,
  layer: 1,
  instanceId: 'i-scorebug',
  generation: 1,
  label: '10 Scorebug',
  graphicName: 'Basketball – Scorebug',
  itemId: 'item-10',
  takeId: 10,
  phase: 'loaded',
  step: 1,
  stepCount: 1,
  atEnd: false,
  journalLen: 12,
  ...over,
});

function seed(opts: { health?: ChannelHealthView[]; onAir?: OnAirEntry[]; renderer?: 'active' | 'restarting' } = {}) {
  store.engine.origin = 'http://127.0.0.1:8686';
  store.engine.token = 't';
  store.settings.document = {
    channels: [
      { id: '1', name: 'Main' },
      { id: '2', name: 'Video Board' },
    ],
  } as never;
  store.playout = {
    rev: 1,
    serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
    show: { id: 's', name: 'Show', revision: 1 },
    selected: 'item-10',
    tally: [],
    channels: {
      '1': { renderer: opts.renderer ?? 'active', onAir: opts.onAir ?? [entry(), entry({ layer: 5, instanceId: 'i-ticker', label: '14 Ticker', takeId: 14, itemId: 'item-14' })] },
      '2': { renderer: 'active', onAir: [] },
    },
    pending: {},
    autosave: { state: 'saved' },
  };
  store.document = {
    schemaVersion: 2, variables: [],
    id: 's',
    name: 'Show',
    groups: [],
    dataSources: [],
    takeIdKeys: [],
    items: [
      { id: 'item-10', takeId: 10, name: 'Scorebug', groupId: null, graphic: { id: 'g1', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: ['startClock', 'setClock'], links: {}, hiddenActions: [] },
      { id: 'item-14', takeId: 14, name: 'Ticker', groupId: null, graphic: { id: 'g2', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 5 }, liveUpdate: true, mappings: [], pinnedActions: [], links: {}, hiddenActions: [] },
    ],
  } as Show;
  manifests.g1 = {
    state: 'ready',
    manifest: {
      id: 'sb',
      name: 'Basketball – Scorebug',
      customActions: [
        { id: 'startClock', name: 'Start clock' },
        { id: 'setClock', name: 'Set clock', schema: { type: 'object', properties: { gameClock: { type: 'string', label: 'Game clock' } } } },
      ],
    },
  };
  manifests.g2 = { state: 'ready', manifest: { id: 'tk', name: 'Ticker', customActions: [] } };
  if (opts.health) store.health = { engine: { state: 'running', version: '', pid: 1, uptime_ms: 1 }, channels: opts.health } as never;
}

const exact = (): ChannelHealthView =>
  ({ id: '1', name: 'Main', recovery: { standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 }, instances: [], pages: [] } }) as never;

function show() {
  instance = mount(OnAirStrip, { target: document.body, props: { now: () => new Date(T0 + 5000) } });
  flushSync();
  return document.querySelector('[data-testid="on-air-strip"]') as HTMLElement;
}

const tick = () => new Promise<void>((r) => setTimeout(r, 0));

beforeEach(() => {
  resetStore();
  resetUi();
  resetApi();
  resetTab();
  forget();
  requests = [];
  document.body.innerHTML = '';
  configureApi({
    origin: () => 'http://127.0.0.1:8686',
    token: () => 't',
    fetch: async (url, init) => {
      requests.push({ url: String(url), method: init?.method ?? 'GET', body: init?.body ? JSON.parse(String(init.body)) : null });
      return new Response(JSON.stringify({ channel: '1', renderer: 'active', dispatched: { seq: 1, instanceId: 'i', generation: 1 } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    },
  });
});
afterEach(() => {
  resetTransport();
  if (instance) unmount(instance);
  instance = null;
});

describe('OnAirStrip', () => {
  it('one chip per layer with text, pinned actions and the standby light', () => {
    seed({ health: [exact()] });
    const strip = show();
    const chips = [...strip.querySelectorAll('[data-testid="chip"]')];
    expect(chips.map((c) => c.querySelector('.text')?.textContent)).toEqual(['L1 · 10 Scorebug', 'L5 · 14 Ticker']);
    expect(chips[0]!.querySelector('[data-testid="pinned-startClock"]')?.textContent).toBe('Start clock');
    expect(chips[0]!.querySelector('[data-testid="pinned-setClock"]')?.textContent).toBe('Set clock…');
    expect(chips[1]!.querySelectorAll('.act')).toHaveLength(0);
    const light = strip.querySelector('[data-testid="standby-light"]') as HTMLElement;
    expect(light.dataset.tone).toBe('ok');
    expect(light.textContent).toContain('Main');
    expect(light.textContent).toContain('Standby ready');
    expect(strip.querySelector('[data-testid="standby-card"]')).toBeNull();
    (light.querySelector('button') as HTMLButtonElement).dispatchEvent(new Event('mouseenter'));
    flushSync();
    expect(strip.querySelector('[data-testid="standby-card"]')?.textContent).toContain('Main has a spare renderer holding the same graphics.');
  });

  it('[■] sends OUT by layer selector and never opens a dialog (D-054)', async () => {
    seed({ health: [exact()] });
    const strip = show();
    const outs = [...strip.querySelectorAll('[data-testid="chip-out"]')] as HTMLButtonElement[];
    outs[1]!.click();
    await tick();
    expect(requests).toEqual([
      { url: 'http://127.0.0.1:8686/api/v1/rundown/out', method: 'POST', body: { selector: { by: 'layer', channel: '1', layer: 5 } } },
    ]);
    expect(ui.dialogs).toEqual([]);
    // A pinned action without a payload fires at once, also without a dialog.
    (strip.querySelector('[data-testid="pinned-startClock"]') as HTMLButtonElement).click();
    await tick();
    expect(requests[1]).toEqual({ url: 'http://127.0.0.1:8686/api/v1/rundown/items/item-10/action/startClock', method: 'POST', body: {} });
    expect(ui.dialogs).toEqual([]);
    expect(store.playout?.selected).toBe('item-10');
  });

  it('a pinned action with a payload opens the form above the chip; Set sends only filled keys', async () => {
    seed({ health: [exact()] });
    const strip = show();
    (strip.querySelector('[data-testid="pinned-setClock"]') as HTMLButtonElement).click();
    flushSync();
    const form = strip.querySelector('[data-testid="action-form"]') as HTMLElement;
    expect(form.textContent).toContain('Set clock · 10 Scorebug');
    expect(form.textContent).toContain('ON AIR');
    expect(form.textContent).toContain('Empty fields are left unchanged. Goes to air at once. Hotkeys paused while typing.');
    const input = form.querySelector('input') as HTMLInputElement;
    input.value = '7:43';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    (form.querySelector('[data-testid="action-send"]') as HTMLButtonElement).click();
    await tick();
    await tick();
    expect(requests).toEqual([
      { url: 'http://127.0.0.1:8686/api/v1/rundown/items/item-10/action/setClock', method: 'POST', body: { gameClock: '7:43' } },
    ]);
    flushSync();
    expect(strip.querySelector('[data-testid="action-form"]')).toBeNull();
    expect(ui.dialogs).toEqual([]);
  });

  it('notes: tag, +1, the click card; the amber standby light; the NDI line; the badge', () => {
    const health: ChannelHealthView = {
      ...exact(),
      recovery: {
        standby: {
          state: 'ready',
          eligibility: 'ready-inexact',
          launchFailures: 0,
          inexact: [{ instanceId: 'i-scorebug', timers: [{ label: 'clock', kind: 'clock', behindMs: 482_000, declared: true }] }],
        },
        pages: [],
        lastFailover: { atUtcMs: T0, durationMs: 200, kind: 'warm', reason: '' },
        instances: [
          {
            instanceId: 'i-scorebug',
            generation: 1,
            layer: 1,
            cued: false,
            journalLen: 1,
            copyOnAir: {
              fidelity: 'replayedTimed',
              timers: [
                { label: 'clock', kind: 'clock', behindMs: 482_000, declared: true },
                { label: 'timed message', kind: 'timer', declared: true },
              ],
            },
          },
        ],
      },
      output: { state: 'ok', pid: null, version: null, cef_version: null, chromium_version: null, paints: null, detail: null, lastRestart: { atUtcMs: T0, reason: 'a sender stopped responding' } },
    };
    seed({ health: [health], renderer: 'restarting' });
    const strip = show();
    const chip = strip.querySelector('[data-testid="chip"]') as HTMLElement;
    expect(chip.querySelector('[data-testid="note-tag"]')?.textContent).toBe('▲ clock up to 8 min 2 s behind');
    expect(chip.querySelector('[data-testid="note-more"]')?.textContent).toBe('+1');
    (chip.querySelector('[data-testid="note-tag"]') as HTMLButtonElement).click();
    flushSync();
    const card = chip.querySelector('[data-testid="note-card"]') as HTMLElement;
    expect(card.textContent).toContain('▲ Scorebug clock may be up to 8 min 2 s behind');
    expect(card.textContent).toContain('▲ Scorebug timed message may differ');
    expect(card.textContent).toContain('Setting the clock fixes what\'s on air, but this note stays until Scorebug is taken again');
    expect([...card.querySelectorAll('.buttons button')].map((b) => b.textContent)).toEqual(['Set clock…', 'Open Health']);
    const light = strip.querySelector('[data-testid="standby-light"]') as HTMLElement;
    expect(light.dataset.tone).toBe('warn');
    expect(light.textContent).toContain('Standby ready · Scorebug clock not exact');
    expect(strip.querySelector('[data-testid="ndi-restarted"]')?.textContent).toMatch(/^▲ NDI output restarted at \d\d:\d\d:\d\d: a sender stopped responding/);
    expect(strip.querySelector('[data-testid="renderer-restarting"]')?.textContent).toBe('⟳ Renderer restarting · command accepted');
    card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }));
    flushSync(); expect(chip.querySelector('[data-testid="note-card"]')).toBeNull();
  });

  it('the failover toast fires once when a later health frame carries a new failover', () => {
    seed({ health: [exact()] });
    show();
    expect(ui.toasts).toEqual([]);
    const failed: ChannelHealthView = {
      ...exact(),
      recovery: {
        standby: { state: 'rebuilding', eligibility: 'not-ready', launchFailures: 0 },
        pages: [],
        instances: [],
        lastFailover: { atUtcMs: T0, durationMs: 200, kind: 'warm', reason: '' },
      },
    };
    store.health = { engine: { state: 'running', version: '', pid: 1, uptime_ms: 1 }, channels: [failed] } as never;
    flushSync();
    expect(ui.toasts).toHaveLength(1);
    expect(ui.toasts[0]!.text).toMatch(/^Main switched to its standby at \d\d:\d\d:\d\d \(0\.2 s\)\. Everything is as it was\.$/);
    expect(ui.toasts[0]!.tone).toBe('warn');
    store.health = { engine: { state: 'running', version: '', pid: 1, uptime_ms: 1 }, channels: [{ ...failed }] } as never;
    flushSync();
    expect(ui.toasts).toHaveLength(1);
    expect(document.querySelector('[data-testid="standby-light"]')?.textContent).toContain('Standby rebuilding…');
  });

  it('a no-payload refusal is reported once, not an unhandled rejected promise', async () => {
    seed(); const strip = show();
    configureApi({ fetch: async () => new Response(JSON.stringify({ title: 'That graphic is no longer on air.', status: 409, kind: 'notOnAir' }), { status: 409, headers: { 'content-type': 'application/problem+json' } }) });
    (strip.querySelector('[data-testid="pinned-startClock"]') as HTMLButtonElement).click();
    await tick(); expect(ui.toasts.map((t) => t.text)).toEqual(['That graphic is no longer on air.']);
  });

  it.each(['pinned-startClock', 'chip-out'])('held %s shows only the transport refusal and never retries', async button => {
    seed(); const strip = show(); vi.useFakeTimers();
    try {
      const fetch = vi.fn(async () => new Response(JSON.stringify({ title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json' } }));
      configureApi({ fetch });
      (strip.querySelector(`[data-testid="${button}"]`) as HTMLButtonElement).click();
      await vi.advanceTimersByTimeAsync(1500); flushSync();
      expect(fetch).toHaveBeenCalledTimes(1); expect(transportStatus.title).toBe('Not sent: settings for Main are being applied. Try again in a moment.');
      expect(transportStatus.channelId).toBe('1'); expect(ui.toasts).toHaveLength(0);
    } finally { vi.useRealTimers(); }
  });

  it('with no recovery block there is no light and no note (engine before D2)', () => {
    seed();
    const strip = show();
    expect(strip.querySelector('[data-testid="standby-light"]')).toBeNull();
    expect(strip.querySelectorAll('[data-testid="note-tag"]')).toHaveLength(0);
    expect(strip.querySelector('[data-testid="renderer-restarting"]')).toBeNull();
  });
});
