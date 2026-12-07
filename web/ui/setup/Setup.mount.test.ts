// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { resetUi } from '../lib/ui.svelte.ts';
import { cleanStatus, twoChannels } from '../settings/fixtures.ts';
import Setup from './Setup.svelte';

vi.mock('./TestThumbnail.svelte', async () => ({ default: (await import('../shell/Page.svelte')).default }));
let instance: ReturnType<typeof mount>;
const requests: { path: string; body: { on?: boolean; channel?: string } }[] = [];
let failStart = false;
const settle = async () => { await new Promise((r) => setTimeout(r, 0)); flushSync(); };
const click = async (id: string) => { document.querySelector<HTMLButtonElement>(`[data-testid=${id}]`)!.click(); await settle(); };
beforeEach(() => {
  resetStore(); resetUi(); requests.length = 0; failStart = false; document.body.innerHTML = '';
  store.settings = { document: twoChannels(), rev: 1, status: cleanStatus() };
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async (url, opts) => {
    const body = opts?.body ? JSON.parse(String(opts.body)) : {};
    requests.push({ path: String(url), body });
    if (failStart && body.on === true && body.channel === '2') return new Response(JSON.stringify({ title: 'Cannot start', status: 503 }), { status: 503, headers: { 'content-type': 'application/problem+json' } });
    return new Response('{}', { headers: { 'content-type': 'application/json' } });
  }) });
});
afterEach(() => { if (instance) unmount(instance); resetApi(); resetUi(); resetStore(); });
it('clones the reactive store into an editable draft; the Test step can start and finish every channel', async () => {
  instance = mount(Setup, { target: document.body }); flushSync();
  expect(document.querySelector('select')?.value).toBe('1080p59.94');
  await click('next'); await click('next'); await click('next');
  await click('test-pattern'); await click('finish');
  expect(requests.filter((r) => r.path.endsWith('/outputs/test-pattern')).map((r) => r.body)).toEqual([
    { on: true, channel: '1' }, { on: true, channel: '2' }, { on: false, channel: '1' }, { on: false, channel: '2' },
  ]);
});
it('stops channels that started even when a later start failed', async () => {
  failStart = true;
  instance = mount(Setup, { target: document.body }); flushSync();
  await click('next'); await click('next'); await click('next'); await click('test-pattern'); await click('finish');
  expect(requests.some((r) => r.body.on === false && r.body.channel === '1')).toBe(true);
});
