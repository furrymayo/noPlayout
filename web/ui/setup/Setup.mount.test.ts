// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { resetUi } from '../lib/ui.svelte.ts';
import { cleanStatus, twoChannels } from '../settings/fixtures.ts';
import { setup as W } from '../wording/setup.ts';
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
it('S9 NDI Tools label is in the wording table', () => {
  expect((W as unknown as Record<string, string>).NDI_TOOLS_LINK).toBe('ndi.video/tools ↗');
});
it('clones the reactive store into an editable draft; the Test step can start and finish every channel', async () => {
  instance = mount(Setup, { target: document.body }); flushSync();
  expect(document.querySelector('select')?.value).toBe('1080p59.94');
  await click('next'); await click('next'); await click('next');
  await click('test-pattern'); await click('finish');
  expect(requests.filter((r) => r.path.endsWith('/outputs/test-pattern')).map((r) => r.body)).toEqual([
    { on: true, channel: '1' }, { on: true, channel: '2' }, { on: false, channel: '1' }, { on: false, channel: '2' },
  ]);
});
it('a committed wizard Apply reaches Test even when the follow-up refresh fails', async () => {
  store.settings.status = cleanStatus({ loadedFrom: 'defaults' });
  configureApi({ fetch: async (_url, opts) => opts?.method === 'PUT' ? Response.json({ rev: 2, warnings: [] }) : Promise.reject(new TypeError('offline')) });
  instance = mount(Setup, { target: document.body }); flushSync();
  await click('next'); await click('next'); await click('next');
  expect(document.querySelector('[data-testid=test-pattern]')).not.toBeNull();
});
it('Finish waits for an in-flight pattern start and stops every successful channel', async () => {
  let release!: () => void;
  const pending = new Promise<void>((resolve) => { release = resolve; });
  configureApi({ fetch: async (url, opts) => {
    const body = opts?.body ? JSON.parse(String(opts.body)) : {};
    requests.push({ path: String(url), body });
    if (body.on && body.channel === '1') await pending;
    return Response.json({});
  } });
  instance = mount(Setup, { target: document.body }); flushSync();
  await click('next'); await click('next'); await click('next');
  await click('test-pattern'); document.querySelector<HTMLButtonElement>('[data-testid=finish]')!.click();
  release(); await settle(); await settle();
  expect(requests.filter((r) => r.body.on === false).map((r) => r.body.channel)).toEqual(['1', '2']);
});
it('stops channels that started even when a later start failed', async () => {
  failStart = true;
  instance = mount(Setup, { target: document.body }); flushSync();
  await click('next'); await click('next'); await click('next'); await click('test-pattern'); await click('finish');
  expect(requests.some((r) => r.body.on === false && r.body.channel === '1')).toBe(true);
});
