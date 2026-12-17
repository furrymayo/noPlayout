// @vitest-environment happy-dom
// UI.md §4: repair controls reuse the approved words, never change a running port before Apply.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { resetStore, store } from '../lib/store.svelte.ts';
import { twoChannels } from './fixtures.ts';
import Remote from './Remote.svelte';

let instance: ReturnType<typeof mount> | undefined;
let edit = vi.fn();
const button = (text: string) => [...document.querySelectorAll('button')].find(b => b.textContent?.trim() === text)!;
const start = () => { instance = mount(Remote, { target: document.body, props: { doc: twoChannels(), errors: [], onedit: edit } }); flushSync(); };
beforeEach(() => { document.body.innerHTML = ''; resetStore(); edit = vi.fn(); });
afterEach(() => { if (instance) unmount(instance); instance = undefined; resetStore(); });

it('API 8686 conflict shows exact status, Use 8687, Choose another and the expanded field', () => {
  store.health = { listener: { state: 'failed', port: 8686, scope: 'anyone', reason: 'Port 8686 is already used by another program.', suggestedPort: 8687 } } as never;
  start();
  expect(document.querySelector('[aria-expanded=true]')).not.toBeNull();
  expect(document.body.textContent).toContain('Port 8686 is already used by another program.');
  button('Choose another').click(); flushSync();
  expect(document.activeElement).toBe(document.querySelector('[data-testid=api-port]'));
  button('Use 8687').click(); flushSync();
  expect(edit).toHaveBeenCalledOnce();
  expect(edit.mock.calls[0]![0].server.port).toBe(8687);
  expect(document.body.textContent).toContain('Port 8686 is already used by another program.');
});

it('RossTalk failure opens Advanced, surfaces its unchanged reason and offers a draft repair', () => {
  // Main currently uses "is in use", not UI.md's API "is already used": audit, do not reword.
  store.health = { rosstalk: { enabled: false, state: 'failed', port: 7788, reason: 'Port 7788 is in use by another program.', tcpClients: 0, lastCommandAt: null, unknownCount: 0 } } as never;
  start();
  expect(document.querySelector('[aria-expanded=true]')).not.toBeNull();
  const field = document.querySelector<HTMLInputElement>('[data-testid=rosstalk-port]');
  expect(field?.value).toBe('7788');
  expect(document.body.textContent).toContain('Port 7788 is in use by another program.');
  button('Choose another').click(); flushSync();
  expect(document.activeElement).toBe(field);
  button('Use 7789').click(); flushSync();
  expect(edit).toHaveBeenCalledOnce();
  expect(edit.mock.calls[0]![0].rosstalk.port).toBe(7789);
  expect(edit.mock.calls[0]![0].server.port).toBe(8686);
  // Startup fallback can leave it off: this port edit must not silently enable a listener.
  expect(edit.mock.calls[0]![0].rosstalk.enabled).toBe(false);
});

it('healthy/off listeners leave Advanced collapsed on a fresh opening', () => {
  store.health = { rosstalk: { enabled: false, state: 'off', port: 7788, tcpClients: 0, lastCommandAt: null, unknownCount: 0 } } as never;
  start();
  expect(document.querySelector('[aria-expanded=false]')).not.toBeNull();
  expect(document.querySelector('[data-testid=api-port]')).toBeNull();
  expect(edit).not.toHaveBeenCalled();
});
