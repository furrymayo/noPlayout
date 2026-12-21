// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from './api.ts';
import { applyFrame, noHooks, resetStore, store } from './store.svelte.ts';
import type { HealthView, MediaSummary } from './types.ts';
import { resetUi, ui } from './ui.svelte.ts';
import ShowMenu from '../shell/ShowMenu.svelte';
import Banners from '../shell/banners/Banners.svelte';
import Health from '../health/Health.svelte';
import Settings from '../settings/Settings.svelte';
import { cleanStatus, twoChannels } from '../settings/fixtures.ts';

const mounted: ReturnType<typeof mount>[] = [];
const settle = async () => { for (let n = 0; n < 30; n++) await Promise.resolve(); flushSync(); };
const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent?.trim() === label)!;
const summary = (patch: Partial<MediaSummary> = {}): MediaSummary => ({ trigger: 'showOpen', total: 2, saved: 2, notSaved: 0, blanked: 0, changed: 0, failedKeptCopy: 0, ...patch });
let rev = 1;
function event(value: MediaSummary) { applyFrame({ epoch: 'test', rev: rev++, kind: 'media', payload: { summary: value } }); flushSync(); }
beforeEach(() => { resetStore(); resetUi(); resetApi(); document.body.innerHTML = ''; rev = 1; store.epoch = 'test'; store.engine.origin = 'http://engine.test'; });
afterEach(async () => { for (const instance of mounted.splice(0)) await unmount(instance); resetStore(); resetApi(); resetUi(); });
it('Check all menu is disabled without web images and queues an empty object when enabled', async () => {
  const fetch = vi.fn(async (url: unknown) => Response.json(String(url).endsWith('/shows') ? { shows: [] } : { queued: ['a', 'b'] }));
  configureApi({ origin: () => store.engine.origin, fetch });
  mounted.push(mount(ShowMenu, { target: document.body })); flushSync();
  document.querySelector<HTMLButtonElement>('[data-testid=show-menu-button]')!.click(); await settle();
  expect(button('Check all web images').disabled).toBe(true);
  expect(button('Check all web images').title).toBe('This show has no web images.');
  store.media = { media: [{ url: 'a' }, { url: 'b' }] as never, notSaved: 2 }; flushSync();
  expect(button('Check all web images').disabled).toBe(false);
  button('Check all web images').click(); await settle();
  expect(fetch).toHaveBeenCalledWith('http://engine.test/api/v1/rundown/media/refresh', expect.objectContaining({ method: 'POST', body: '{}' }));
  expect(ui.toasts.at(-1)?.text).toBe('Checking 2 web images…');
});
it.each([1, 2])('show-open summary toast vs banner has real plurals (%s)', async n => {
  mounted.push(mount(Banners, { target: document.body })); flushSync();
  event(summary({ total: n, saved: n })); await settle();
  expect(ui.toasts.at(-1)?.text).toBe(n === 1 ? 'The web image is saved for offline.' : 'All 2 web images saved for offline.');
  expect(document.querySelector('[data-testid=banner-media]')).toBeNull();
  event(summary({ total: 12, saved: 12 - n, notSaved: n, blanked: n, changed: n })); await settle();
  const banner = document.querySelector('[data-testid=banner-media]')!;
  expect(banner.textContent).toContain(`${n} of 12 web images ${n === 1 ? "isn't" : "aren't"} saved for offline.`);
  expect(banner.textContent).toContain(`${n} won't show on air: open the item marked ● ! image.`);
  expect(banner.textContent).toContain(`${n} changed on the website since the show was saved; the new ${n === 1 ? 'image is' : 'images are'} in use.`);
  button('Later').click(); flushSync(); expect(document.querySelector('[data-testid=banner-media]')).toBeNull();
  event(summary({ trigger: 'checkAll', total: 12, saved: 11, notSaved: 1 })); await settle();
  expect(document.querySelector('[data-testid=banner-media]')).not.toBeNull();
  event(summary({ trigger: 'checkAll' })); await settle();
  expect(document.querySelector('[data-testid=banner-media]')).toBeNull();
});
it('a summary banner can Check all before the first list or Health answer arrives', async () => {
  const fetch = vi.fn(async () => Response.json({ queued: [] }));
  configureApi({ origin: () => store.engine.origin, fetch });
  mounted.push(mount(Banners, { target: document.body })); flushSync();
  event(summary({ notSaved: 1, saved: 1 })); await settle();
  button('Check all web images').click(); await settle();
  expect(fetch).toHaveBeenCalledWith('http://engine.test/api/v1/rundown/media/refresh', expect.objectContaining({ body: '{}' }));
});
it('check-all summary toast drops zero clauses and never claims unsaved images are saved', async () => {
  mounted.push(mount(Banners, { target: document.body })); flushSync();
  event(summary({ trigger: 'checkAll', total: 12, changed: 1, failedKeptCopy: 2 })); await settle();
  expect(ui.toasts.at(-1)?.text).toBe("Checked 12 web images: 1 changed, 2 can't be loaded (saved copies kept).");
  event(summary({ trigger: 'checkAll', changed: 0, failedKeptCopy: 1 })); await settle();
  expect(ui.toasts.at(-1)?.text).toBe("Checked 2 web images: 1 can't be loaded (saved copies kept).");
  event(summary({ trigger: 'checkAll', total: 1, saved: 1 })); await settle();
  expect(ui.toasts.at(-1)?.text).toBe('Checked 1 web image: all saved for offline.');
  event(summary({ trigger: 'checkAll', saved: 1, notSaved: 1 })); await settle();
  expect(ui.toasts.at(-1)?.text).not.toContain('all saved for offline');
});
it('show changes clear the old media list and summary; every media event invalidates the list', () => {
  const mediaChanged = vi.fn();
  expect(applyFrame({ epoch: 'test', rev: 1, kind: 'media', payload: { url: 'a' } }, { ...noHooks, mediaChanged })).toBe('applied');
  expect(mediaChanged).toHaveBeenCalledOnce();
  store.media = { media: [], notSaved: 0 };
  event(summary({ notSaved: 1 }));
  applyFrame({ epoch: 'test', rev: 5, kind: 'show', payload: { opened: { id: 'new', name: 'New', revision: 1 } } });
  expect(store.media).toBeNull(); expect(store.mediaSummary).toBeNull();
});
it('settings approval changes invalidate the shared media list', () => {
  const mediaChanged = vi.fn();
  applyFrame({ epoch: 'test', rev: 1, kind: 'settings', payload: { rev: 2, status: cleanStatus() } }, { ...noHooks, mediaChanged });
  expect(mediaChanged).toHaveBeenCalledOnce();
});
it('Health web images row appears only with mediaTotal > 0, before Events, and runs Check all', async () => {
  const fetch = vi.fn(async () => Response.json({ queued: [] })); configureApi({ origin: () => store.engine.origin, fetch });
  store.health = { engine: { state: 'running', uptime_ms: 0 }, channels: [], playout: { instances: [], unknownTakeIds: [], mediaTotal: 0, mediaNotSaved: 0 } } as unknown as HealthView;
  mounted.push(mount(Health, { target: document.body })); flushSync();
  expect(document.querySelector('[data-testid=health-media]')).toBeNull();
  store.health!.playout!.mediaTotal = 2; flushSync();
  expect(document.querySelector('[data-testid=health-media]')?.textContent).toContain('2 saved for offline');
  store.health!.playout!.mediaNotSaved = 1; store.health!.playout!.mediaBlanked = 1; flushSync();
  const row = document.querySelector('[data-testid=health-media]')!;
  expect(row.textContent).toContain('1 of 2 not saved for offline'); expect(row.textContent).toContain("· 1 won't show on air");
  expect(document.body.textContent!.indexOf('Web images')).toBeLessThan(document.body.textContent!.indexOf('Events'));
  button('Check all web images').click(); await settle(); expect(fetch).toHaveBeenCalledOnce();
});
it('Settings Remove stages approval removal, Discard cancels, and Apply sends an explicit list via PUT', async () => {
  const saved = twoChannels(); saved.media = { lanImageHosts: ['device.test:8080', 'other.test:443'] };
  store.engine.token = 'fixture-launch'; store.settings = { document: saved, rev: 1, status: cleanStatus() };
  const writes: unknown[] = [];
  configureApi({ origin: () => store.engine.origin, fetch: vi.fn(async (_url, opts) => {
    if (opts?.method === 'PUT') { const body = JSON.parse(String(opts.body)); writes.push(body); saved.media = body.media; return Response.json({ rev: 2, warnings: [] }); }
    return Response.json({ document: saved, rev: 2, status: cleanStatus() });
  }) });
  mounted.push(mount(Settings, { target: document.body, props: { section: 'general' } })); flushSync();
  expect(document.body.textContent).toContain('Images from your network');
  button('Remove').click(); flushSync();
  expect(writes).toHaveLength(0); expect(ui.dialogs).toHaveLength(0);
  expect(document.body.textContent).toContain("Images from device.test:8080 won't load in new web images. Copies already saved stay in use.");
  button('Discard').click(); flushSync(); expect(document.querySelectorAll('[data-testid=lan-image-host]')).toHaveLength(2);
  button('Remove').click(); flushSync(); button('Apply').click(); await settle();
  expect(writes).toEqual([expect.objectContaining({ media: { lanImageHosts: ['other.test:443'] } })]);
});
it('remote Settings lists approvals read-only with D64-77 and the D64-78 empty state', async () => {
  const saved = twoChannels(); saved.media = { lanImageHosts: ['device.test:80'] }; store.settings = { document: saved, rev: 1, status: cleanStatus() };
  mounted.push(mount(Settings, { target: document.body, props: { section: 'general' } })); flushSync();
  expect(document.body.textContent).toContain('device.test'); expect(button('Remove')).toBeUndefined();
  const section = document.querySelector('[data-testid=lan-image-hosts]')!;
  expect(section.querySelectorAll('p')[1]?.textContent).toBe('Devices can be added or removed only on the playout computer.');
  expect(section.querySelectorAll('p')[0]?.textContent).toBe("Devices on your local network that noPlayout may load web images from. Set on this computer only; shows don't carry it.");
  store.settings.document = { ...saved, media: { lanImageHosts: [] } }; store.settings.rev = 2; flushSync();
  expect(document.body.textContent).toContain('None. Devices are added on the playout computer: press Allow… on the image there.');
  expect(document.body.textContent).not.toContain('press Allow… on the image to add it here.');
});
it('launch-token Settings keeps D64-40 and hides D64-77/78', () => {
  const saved = twoChannels(); saved.media = { lanImageHosts: [] };
  store.engine.token = 'fixture-launch'; store.settings = { document: saved, rev: 1, status: cleanStatus() };
  mounted.push(mount(Settings, { target: document.body, props: { section: 'general' } })); flushSync();
  expect(document.body.textContent).toContain('None. When a show uses an image from a device on your network, press Allow… on the image to add it here.');
  expect(document.body.textContent).not.toContain('Devices can be added or removed only on the playout computer.');
  expect(document.body.textContent).not.toContain('None. Devices are added on the playout computer: press Allow… on the image there.');
});
