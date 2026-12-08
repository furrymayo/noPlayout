// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import * as transport from '../playout/actions.ts';
import ShowMenu from './ShowMenu.svelte';
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
const settle = async () => { await vi.advanceTimersByTimeAsync(0); flushSync(); };
let instance: ReturnType<typeof mount>;
afterEach(async () => { transport.resetTransport(); await unmount(instance); vi.restoreAllMocks(); vi.useRealTimers(); resetApi(); resetUi(); resetStore(); });
it('clear-before-open uses the bounded chain, preempts unsent transport and awaits its answer', async () => {
  vi.useFakeTimers(); resetStore(); resetUi();
  store.document = { id: 's', items: [] } as never;
  store.playout = { show: { id: 's', name: 'Current' }, channels: { '1': { onAir: [{}] } } } as never;
  const wire: string[] = [];
  let opens = 0;
  let clearAnswer!: (response: Response) => void;
  configureApi({ origin: () => 'http://localhost', fetch: async url => {
    const route = String(url).split('/').at(-1)!; wire.push(route);
    if (route === 'shows') return json({ shows: [{ id: 'other', name: 'Other' }] });
    if (route === 'open' && ++opens === 1) return json({ kind: 'conflict', title: 'Clear before opening.' }, 409);
    if (route === 'clear-all') return new Promise<Response>(resolve => { clearAnswer = resolve; });
    return json({});
  } });
  let prepare!: () => void;
  const lateTake = vi.fn();
  void transport.sendTransport(async (_dispatched, current) => { await new Promise<void>(resolve => { prepare = resolve; }); if (current()) lateTake(); });
  const send = vi.spyOn(transport, 'sendTransport');
  instance = mount(ShowMenu, { target: document.body }); flushSync();
  (document.querySelector('[data-testid="show-menu-button"]') as HTMLButtonElement).click(); await settle();
  (document.querySelector('.show-row') as HTMLButtonElement).click(); await settle();
  ui.dialogs[0]!.resolve({ button: 'clear' }); await settle();
  expect(wire).toEqual(['shows', 'open', 'clear-all']);
  expect(send).toHaveBeenCalledTimes(1);
  prepare(); await settle(); expect(lateTake).not.toHaveBeenCalled();
  expect(opens).toBe(1);
  clearAnswer(json({})); await settle(); expect(opens).toBe(2);
});

// F2, adopted from review-r3/i6-probes/zz-f-showmenu.mount.test.ts.
it('show-menu clear after a dispatched hung TAKE keeps the exact 25 ms dispatch gap', async () => {
  vi.useFakeTimers(); resetStore(); resetUi();
  store.document = { id: 's', items: [] } as never;
  store.playout = { show: { id: 's', name: 'Current' }, channels: { '1': { onAir: [{}] } } } as never;
  const wire: { route: string; at: number }[] = [];
  const start = Date.now();
  let opens = 0;
  configureApi({ origin: () => 'http://localhost', fetch: async url => {
    const route = String(url).split('/').at(-1)!;
    if (route === 'take' || route === 'clear-all') wire.push({ route, at: Date.now() - start });
    if (route === 'take') return new Promise(() => {});
    if (route === 'shows') return json({ shows: [{ id: 'other', name: 'Other' }] });
    if (route === 'open' && ++opens === 1) return json({ kind: 'conflict', title: 'Clear before opening.' }, 409);
    return json({});
  } });
  instance = mount(ShowMenu, { target: document.body }); flushSync();
  void transport.sendTransport((dispatched) => transport.take(dispatched)); await settle();
  expect(wire).toEqual([{ route: 'take', at: 0 }]);
  await vi.advanceTimersByTimeAsync(1);
  (document.querySelector('[data-testid="show-menu-button"]') as HTMLButtonElement).click(); await settle();
  (document.querySelector('.show-row') as HTMLButtonElement).click(); await settle();
  ui.dialogs[0]!.resolve({ button: 'clear' }); await settle();
  await vi.advanceTimersByTimeAsync(23);
  expect(wire).toEqual([{ route: 'take', at: 0 }]);
  await vi.advanceTimersByTimeAsync(1); await settle();
  expect(wire).toEqual([{ route: 'take', at: 0 }, { route: 'clear-all', at: 25 }]);
  expect(opens).toBe(2);
});
