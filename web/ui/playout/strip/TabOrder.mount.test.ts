// @vitest-environment happy-dom
// Mini keys run m1-501: with the macOS Keyboard navigation setting, WKWebView's Tab skipped
// buttons, so a graphic's pinned actions ("Start clock") could not be reached from the
// keyboard. The window's own Tab order (lib/tab-order.ts) visits every control.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { resetStore, store } from '../../lib/store.svelte.ts';
import type { Show } from '../../lib/types.ts';
import { resetUi } from '../../lib/ui.svelte.ts';
import { installTabOrder, nextFocus } from '../../lib/tab-order.ts';
import { forget, manifests } from '../data/manifests.svelte.ts';
import { resetTab } from '../monitors/channel.svelte.ts';
import { resetTransport } from '../actions.ts';
import OnAirStrip from './OnAirStrip.svelte';

let instance: ReturnType<typeof mount> | null = null;
let uninstall: (() => void) | null = null;
const traced: string[] = [];

function seed() {
  store.settings.document = { channels: [{ id: '1', name: 'Main' }] } as never;
  store.playout = {
    rev: 1,
    serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
    show: { id: 's', name: 'Show', revision: 1 },
    selected: 'item-10',
    tally: [],
    channels: {
      '1': {
        renderer: 'active',
        onAir: [{ takeSeq: 1, layer: 1, instanceId: 'i-sb', generation: 1, label: '10 Scorebug', graphicName: 'Scorebug', itemId: 'item-10', takeId: 10, phase: 'loaded', step: 1, stepCount: 1, atEnd: false, journalLen: 1 }],
      },
    },
    pending: {},
    autosave: { state: 'saved' },
  } as never;
  store.document = {
    schemaVersion: 2, variables: [], id: 's', name: 'Show', groups: [], dataSources: [], takeIdKeys: [],
    items: [{ id: 'item-10', takeId: 10, name: 'Scorebug', groupId: null, graphic: { id: 'g1', versionHash: 'h' }, data: {}, target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: ['startClock'], links: {}, hiddenActions: [] }],
  } as Show;
  manifests.g1 = { state: 'ready', manifest: { id: 'sb', name: 'Scorebug', customActions: [{ id: 'startClock', name: 'Start clock' }] } };
}

function tab(shiftKey = false, altKey = false) {
  const e = new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', shiftKey, altKey, bubbles: true, cancelable: true });
  (document.activeElement ?? document.body).dispatchEvent(e);
  return e;
}

beforeEach(() => {
  resetStore();
  resetUi();
  resetTab();
  forget();
  traced.length = 0;
  document.body.innerHTML = '<input id="search" aria-label="Search"><div id="host"></div>';
  seed();
  instance = mount(OnAirStrip, { target: document.getElementById('host')!, props: { now: () => new Date() } });
  flushSync();
  uninstall = installTabOrder(window, (line) => traced.push(line));
});
afterEach(() => {
  uninstall?.();
  resetTransport();
  if (instance) unmount(instance);
  instance = null;
});

describe('Tab order (lib/tab-order.ts)', () => {
  it('Tab and Option+Tab reach a pinned action button from the body', () => {
    const start = document.querySelector('[data-testid="pinned-startClock"]');
    for (const alt of [false, true]) {
      (document.activeElement as HTMLElement | null)?.blur();
      const seen: Element[] = [];
      for (let i = 0; i < 6 && document.activeElement !== start; i++) {
        expect(tab(false, alt).defaultPrevented).toBe(true);
        seen.push(document.activeElement!);
      }
      expect(document.activeElement).toBe(start);
      expect(seen[0]?.id).toBe('search');
    }
    expect(traced).toContain('focus BUTTON Start clock');
  });

  it('Shift+Enter presses the focused pinned action once; plain Enter does not', async () => {
    const start = document.querySelector<HTMLButtonElement>('[data-testid="pinned-startClock"]')!;
    let clicks = 0;
    start.addEventListener('click', () => clicks++);
    start.focus();
    const enter = (shiftKey: boolean) => {
      const e = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', shiftKey, bubbles: true, cancelable: true });
      start.dispatchEvent(e);
      return e;
    };
    expect(enter(false).defaultPrevented).toBe(false);
    expect(clicks).toBe(0);
    expect(enter(true).defaultPrevented).toBe(true);
    expect(clicks).toBe(1);
    expect(traced).toContain('press BUTTON Start clock');
  });

  it('Shift+Tab goes back and wraps', () => {
    const order = [document.getElementById('search')!, ...document.querySelectorAll<HTMLElement>('#host button')];
    order[0]!.focus();
    tab(true);
    expect(document.activeElement).toBe(order[order.length - 1]);
    expect(nextFocus(order, order[order.length - 1]!, false)).toBe(order[0]);
  });

  it('leaves a modal dialog and an already-handled Tab alone', () => {
    const search = document.getElementById('search')!;
    search.focus();
    const handled = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    handled.preventDefault();
    search.dispatchEvent(handled);
    expect(document.activeElement).toBe(search);
    const modal = document.createElement('div');
    modal.setAttribute('aria-modal', 'true');
    document.body.append(modal);
    expect(tab().defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(search);
  });

  it('skips hidden and disabled controls', () => {
    const hidden = document.createElement('button');
    hidden.style.display = 'none';
    const off = document.createElement('button');
    off.disabled = true;
    document.body.prepend(hidden, off);
    document.getElementById('search')!.focus();
    tab(true);
    expect(document.activeElement).not.toBe(hidden);
    expect(document.activeElement).not.toBe(off);
  });
});
