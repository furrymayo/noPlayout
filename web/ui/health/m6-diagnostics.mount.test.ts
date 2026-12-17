// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore } from '../lib/store.svelte.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import { resetRing } from './ring.svelte.ts';
import Health from './Health.svelte';

let instance: ReturnType<typeof mount> | undefined;
const writeText = vi.fn();
const fetcher = vi.fn();
beforeEach(() => {
  document.body.innerHTML = ''; resetStore(); resetUi(); resetRing();
  writeText.mockReset(); fetcher.mockReset();
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  configureApi({ origin: () => 'http://localhost', token: () => null, fetch: fetcher });
});
afterEach(() => { if (instance) unmount(instance); instance = undefined; resetApi(); resetRing(); resetStore(); resetUi(); });
const copy = async () => {
  instance = mount(Health, { target: document.body }); flushSync();
  [...document.querySelectorAll('button')].find(b => b.textContent === 'Copy diagnostics')!.click();
  await new Promise(r => setTimeout(r, 0)); flushSync();
};
it('Copy diagnostics copies the entire API bundle unchanged, including all 500 redacted lines and Health', async () => {
  // Delivery fixture, not a claim of real-engine redaction (Rust m6_diagnostics tests that).
  const bundle = { versions: { engine: 'test', os: 'test', cef: 'test', ndiRuntime: 'test' }, settings: { server: { accessToken: { set: true } } }, health: { engine: { state: 'running' } }, log: Array.from({ length: 500 }, (_, i) => `line ${i} token=[redacted]`) };
  fetcher.mockResolvedValue(Response.json(bundle)); writeText.mockResolvedValue(undefined);
  await copy();
  expect(String(fetcher.mock.calls[0]![0])).toBe('http://localhost/api/v1/diagnostics');
  expect(writeText).toHaveBeenCalledOnce();
  expect(JSON.parse(writeText.mock.calls[0]![0])).toEqual(bundle);
  expect(ui.toasts.at(-1)?.text).toBe('Diagnostics copied. Paste them into your message.');
});
it.each(['request', 'clipboard'])('Copy diagnostics reports %s failure and never claims success', async failure => {
  if (failure === 'request') fetcher.mockRejectedValue(new Error('offline'));
  else { fetcher.mockResolvedValue(Response.json({ log: [] })); writeText.mockRejectedValue(new Error('denied')); }
  await copy();
  expect(ui.toasts.at(-1)?.text).toBe("Diagnostics couldn't be copied. Try again.");
  expect(ui.toasts.some(t => t.text === 'Diagnostics copied. Paste them into your message.')).toBe(false);
});
