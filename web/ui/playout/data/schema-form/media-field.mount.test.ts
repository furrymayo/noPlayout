// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../../lib/api.ts';
import { resetStore, store } from '../../../lib/store.svelte.ts';
import type { MediaEntry, OnAirHold } from '../../../lib/types.ts';
import { resetUi, ui } from '../../../lib/ui.svelte.ts';
import Dialogs from '../../../shell/Dialogs.svelte';
import Field from './Field.svelte';
import { fieldsOf } from './model.ts';

const url = 'https://example.test/logo.png';
const copy = { src: `/media/${'a'.repeat(64)}.png`, mediaType: 'png' as const, bytes: 48 * 1024, width: 600, height: 600, fetchedAt: new Date(2026, 11, 12, 9, 10).getTime() };
const field = fieldsOf({ properties: { logo: { type: 'string', gddType: 'file-path/image-path', title: 'Away logo' } } })[0]!;
const mounted: ReturnType<typeof mount>[] = [];
const requests: { path: string; body: unknown }[] = [];
const settle = async () => { for (let n = 0; n < 30; n++) await Promise.resolve(); flushSync(); };
function entry(patch: Partial<MediaEntry> = {}): MediaEntry {
  return { url, state: 'saved', category: null, copy, checkedAt: copy.fetchedAt, previous: null, approvalHost: null, blanked: false, changedAtOpen: false, large: false, pinLimit: false, items: ['item'], fields: [{ item: 'item', key: 'logo', onAir: null }], ...patch };
}
function start(patch: Partial<MediaEntry> = {}, props: Record<string, unknown> = {}) {
  store.media = { media: [entry(patch)], notSaved: patch.copy === null ? 1 : 0 };
  mounted.push(mount(Field, { target: document.body, props: { field, value: url, itemId: 'item', onInput: () => {}, ...props } }));
  flushSync();
}
const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent?.trim() === label);
beforeEach(() => {
  resetStore(); resetUi(); resetApi(); document.body.innerHTML = ''; requests.length = 0;
  store.engine.origin = 'http://engine.test'; store.engine.token = 'fixture-launch';
  configureApi({ origin: () => store.engine.origin, token: () => store.engine.token, fetch: vi.fn(async (path, opts) => {
    requests.push({ path: String(path), body: opts?.body ? JSON.parse(String(opts.body)) : null });
    if (String(path).endsWith('/use-previous')) {
      const current = store.media!.media[0]!;
      return Response.json({ ...current, copy: { ...current.copy, fetchedAt: current.previous!.fetchedAt }, previous: { fetchedAt: current.copy!.fetchedAt } });
    }
    return Response.json({ lanImageHosts: ['device.test:8080'], queued: [url] });
  }) });
});
afterEach(async () => { for (const instance of mounted.splice(0)) await unmount(instance); resetUi(); resetStore(); resetApi(); });

it.each([
  ['D64-01', {}, 'Saved for offline · PNG · 48 KB · 600 × 600 · checked 12 Dec 09:10', 'ok'],
  ['D64-02', { state: 'fetching', copy: null }, 'Saving for offline…', 'muted'],
  ['D64-03', { state: 'fetching' }, 'Checking the website… The saved copy stays in use.', 'muted'],
  ['D64-04', { state: 'notSaved', copy: null }, 'Not saved for offline yet. On air it loads from the web.', 'warn'],
  ['D64-05', { state: 'notSaved', copy: null, pinLimit: true }, 'Not saved for offline: this show already keeps 512 web images, the most it can. On air it loads from the web.', 'warn'],
  ['D64-06', { state: 'unreachableUsingCopy', category: 'unreachable' }, "The website can't be reached. Using the saved copy from 12 Dec 09:10.", 'warn'],
  ['D64-07', { changedAtOpen: true }, 'This image changed on the website since the show was saved.', 'warn'],
  ['D64-08', { large: true }, 'Large image (600 × 600). Images up to 2048 × 2048 use less memory on air.', 'ok'],
  ['D64-09', { state: 'refused', category: 'blockedAddress', copy: null, blanked: true }, "noPlayout doesn't load images from this address. Not shown on air.", 'error'],
] as const)('%s renders the approved state and delivery tone', (_id, patch, text, tone) => {
  start(patch as Partial<MediaEntry>);
  expect(document.querySelector('[data-testid=media-status]')?.textContent).toContain(text);
  expect(document.querySelector('[data-testid=media-status]')?.getAttribute('data-tone')).toBe(tone);
  expect(document.body.textContent).not.toContain("A file in the graphic's package");
});
it.each([
  ['unreachable', "The website can't be reached.", "Check this computer's internet connection, or try ↻ Refresh from web later."],
  ['blockedAddress', "noPlayout doesn't load images from this address.", "Addresses on this computer itself (such as localhost) and self-assigned addresses are never used for images, so a show file can't reach devices it shouldn't. Put the image on a website or a server on your network."],
  ['lanNotApproved', 'Images from device.test:8080 need your OK on this computer.', 'device.test:8080 is a device on your local network. Press Allow… to let noPlayout load images from it.'],
  ['timeout', "The website didn't answer in time.", 'Try ↻ Refresh from web later.'],
  ['notAnImage', 'This address gives a web page, not an image.', "Use the image's own address: right-click the image in a browser and choose Copy Image Address."],
  ['tooLarge', 'This image is too large.', 'noPlayout takes images up to 16 MB (SVG up to 2 MB) and about 16 million pixels, such as 4096 × 4096.'],
  ['unsafeSvg', "This SVG contains scripts or links to other files, so noPlayout won't use it.", 'Export it again as a plain SVG, or use a PNG.'],
  ['tls', "The website's security certificate isn't valid, so noPlayout won't use it.", "noPlayout doesn't skip this check. Ask the website's owner, or use another address for the image."],
  ['httpStatus', "The website won't send this image.", 'Check the address: the image may have moved or been removed.'],
] as const)('%s reason composes with blanked, passthrough and copy consequences', async (category, reason, help) => {
  for (const delivery of ['blanked', 'web', 'copy']) {
    start({ category, approvalHost: category === 'lanNotApproved' ? 'device.test:8080' : null, state: delivery === 'copy' ? 'unreachableUsingCopy' : 'notSaved', copy: delivery === 'copy' ? copy : null, blanked: delivery === 'blanked' });
    const status = document.querySelector('[data-testid=media-status]')!;
    expect(status.textContent).toContain(`${reason} ${delivery === 'blanked' ? 'Not shown on air.' : delivery === 'web' ? 'On air it loads from the web, if it can.' : 'Using the saved copy from 12 Dec 09:10.'}`);
    expect(status.getAttribute('data-tone')).toBe(delivery === 'blanked' ? 'error' : 'warn');
    expect(status.querySelector('[data-testid=media-reason]')?.getAttribute('title')).toBe(help);
    await unmount(mounted.pop()!);
  }
});
it('D64-22/23 hints and compact/action/nested fields never render web status or thumbnails', async () => {
  const imageChoice = fieldsOf({ properties: { logo: { type: 'string', gddType: 'file-path/image-path', enum: ['assets/logo.png', url] } } })[0]!;
  for (const props of [{ value: 'assets/logo.png' }, { compact: true }, { itemId: undefined }, { field: imageChoice, value: 'assets/logo.png' }]) {
    start({}, props);
    expect(document.querySelector('[data-testid=media-status]')).toBeNull();
    expect(document.querySelector('img')).toBeNull();
    if (props.value) expect(document.body.textContent).toContain('Web images are saved on this computer for offline use.');
    await unmount(mounted.pop()!);
  }
  start({}, { field: fieldsOf({ properties: { file: { type: 'string', gddType: 'file-path' } } })[0] });
  expect(document.body.textContent).toContain("A file in the graphic's package, such as assets/logo.svg");
  expect(document.querySelector('img')).toBeNull();
});
it('O1 uses only the engine copy path, lazily, and rejects any web src from the wire', async () => {
  start();
  const image = document.querySelector('img')!;
  expect(image.getAttribute('src')).toBe(`http://engine.test${copy.src}`);
  expect(image.getAttribute('loading')).toBe('lazy');
  expect(image.getAttribute('height')).toBe('24');
  expect(image.getAttribute('title')).toContain('Saved for offline · PNG');
  expect(image.src).not.toBe(url);
  await unmount(mounted.pop()!);
  start({ copy: { ...copy, src: url } });
  expect(document.querySelector('img')).toBeNull();
});
it('buttons order Allow, previous/newer, Refresh; block hides Refresh and fetching disables it', async () => {
  start({ category: 'lanNotApproved', approvalHost: 'device.test:8080', previous: { fetchedAt: copy.fetchedAt - 1000 } });
  expect([...document.querySelectorAll('button')].map(b => b.textContent?.trim())).toEqual(['Allow…', 'Use previous image', '↻ Refresh from web']);
  await unmount(mounted.pop()!);
  start({ previous: { fetchedAt: copy.fetchedAt + 1000 }, state: 'fetching' });
  expect(button('Use newer image')).toBeDefined();
  expect(button('↻ Refresh from web')?.disabled).toBe(true);
  await unmount(mounted.pop()!);
  start({ category: 'blockedAddress', copy: null, blanked: true, state: 'refused' });
  expect(button('↻ Refresh from web')).toBeUndefined();
});
it.each([
  [{ held: 'copy', heldFetchedAt: copy.fetchedAt, next: 'copy' }, 'On air it keeps the image from 12 Dec 09:10. The next TAKE shows the new one.'],
  [{ held: 'web', heldFetchedAt: null, next: 'copy' }, 'On air it loaded the image from the web. The next TAKE uses the saved copy.'],
  [{ held: 'copy', heldFetchedAt: copy.fetchedAt, next: 'none' }, 'On air it keeps the image it went on with. The next TAKE shows no image.'],
  [{ held: 'copy', heldFetchedAt: null, next: 'copy' }, 'On air it keeps the image it went on with. The next TAKE shows the new one.'],
  [{ held: 'none', heldFetchedAt: null, next: 'copy' }, 'On air it shows no image. The next TAKE shows the saved copy.'],
  [{ held: 'none', heldFetchedAt: null, next: 'web' }, 'On air it shows no image. The next TAKE loads the image from the web.'],
] as const)('on-air line mapping %j beats the large-image note', (onAir, text) => {
  start({ large: true, fields: [{ item: 'item', key: 'logo', onAir: onAir as OnAirHold }] });
  expect(document.body.textContent).toContain(text);
  expect(document.body.textContent).not.toContain('Large image');
  const second = document.querySelector('[data-testid=media-status] .second')!;
  expect(second.classList.contains('error')).toBe(onAir.held === 'none');
  expect(second.querySelector('span')?.textContent ?? '').toBe(onAir.held === 'none' ? '● !' : '');
  expect(document.querySelector('[data-testid=media-status]')?.getAttribute('data-tone')).toBe('ok');
});
it('the D64-79 line-2 glyph and error tone clear when TAKE clears the hold', () => {
  start({ fields: [{ item: 'item', key: 'logo', onAir: { held: 'none', next: 'copy', heldFetchedAt: null } }] });
  expect(document.querySelector('.second.error')?.textContent).toBe('● ! On air it shows no image. The next TAKE shows the saved copy.');
  store.media = { media: [entry()], notSaved: 0 }; flushSync();
  expect(document.querySelector('.second')).toBeNull();
  expect(document.querySelector('[data-testid=media-status]')?.getAttribute('data-tone')).toBe('ok');
});
it.each(['Enter', 'Escape'])('Allow confirm defaults to Cancel and %s sends no request', async key => {
  start({ state: 'refused', category: 'lanNotApproved', approvalHost: 'device.test:8080', copy: null, blanked: true });
  mounted.push(mount(Dialogs, { target: document.body })); flushSync();
  expect(ui.dialogs).toHaveLength(0);
  button('Allow…')!.click(); await settle();
  expect(ui.dialogs[0]?.buttons.find(b => b.isDefault)?.id).toBe('cancel');
  expect(document.activeElement?.getAttribute('data-testid')).toBe('dialog-button-cancel');
  expect(document.body.textContent).toContain('The website sends this image from device.test:8080, a device on your local network, not a website.');
  document.querySelector('[role=dialog]')!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })); await settle();
  expect(ui.dialogs).toHaveLength(0); expect(requests).toHaveLength(0);
});
it('Allow uses raw approvalHost, strips default port only for display, then toasts D64-33', async () => {
  start({ category: 'lanNotApproved', approvalHost: 'device.test:443' });
  mounted.push(mount(Dialogs, { target: document.body })); flushSync();
  button('Allow…')!.click(); await settle();
  expect(document.body.textContent).toContain('Allow images from device.test?');
  button('Allow device.test')!.click(); await settle();
  expect(requests[0]).toEqual({ path: 'http://engine.test/api/v1/media/lan-hosts', body: { host: 'device.test:443' } });
  expect(ui.toasts.at(-1)?.text).toBe('Images from device.test allowed on this computer. Saving Away logo for offline…');
});
it('same-host Allow prompt uses D64-29, not the redirect variant', async () => {
  const localUrl = 'http://device.test:8080/logo.png';
  start({ url: localUrl, category: 'lanNotApproved', approvalHost: 'device.test:8080' }, { value: localUrl });
  mounted.push(mount(Dialogs, { target: document.body })); flushSync();
  button('Allow…')!.click(); await settle();
  expect(document.body.textContent).toContain('device.test:8080 is a device on your local network, not a website.');
  expect(document.body.textContent).not.toContain('The website sends this image');
  button('Cancel')!.click(); await settle();
});
it('matching is by item/key and a newly typed URL never shows the previous URL copy', () => {
  start({}, { value: 'https://elsewhere.test/new.png' });
  expect(document.querySelector('img')).toBeNull();
  expect(document.body.textContent).toContain('Not saved for offline yet. On air it loads from the web.');
});
it.each([null, 'device.test:8080'])('remote Allow (%s) shows D64-35/36 with no prompt or request', async approvalHost => {
  store.engine.token = null;
  start({ category: 'lanNotApproved', approvalHost });
  button('Allow…')!.click(); await settle();
  expect(ui.dialogs).toHaveLength(0); expect(requests).toHaveLength(0);
  expect(ui.toasts.at(-1)?.text).toBe(approvalHost
    ? 'Images from device.test:8080 can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.'
    : 'Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.');
});
it('Refresh toasts D64-46 only after changed bytes arrive; unchanged/failure stays quiet', async () => {
  store.playout = { show: { id: 'show', name: 'Show', revision: 1 }, channels: { '1': { onAir: [{ itemId: 'item' }] } } } as never;
  start();
  button('↻ Refresh from web')!.click(); await settle();
  expect(requests[0]).toEqual({ path: 'http://engine.test/api/v1/rundown/media/refresh', body: { url } });
  expect(ui.toasts).toHaveLength(0);
  store.media = { media: [entry({ state: 'fetching' })], notSaved: 0 }; flushSync();
  store.media = { media: [entry({ copy: { ...copy, src: `/media/${'b'.repeat(64)}.png` } })], notSaved: 0 }; await settle();
  expect(ui.toasts.at(-1)?.text).toBe('Away logo updated from the web. Use previous image puts the old one back. The next TAKE shows it.');
  resetUi();
  button('↻ Refresh from web')!.click(); await settle();
  store.media = { media: [entry({ state: 'unreachableUsingCopy', category: 'timeout', copy: { ...copy, src: `/media/${'b'.repeat(64)}.png` } })], notSaved: 0 }; await settle();
  expect(ui.toasts).toHaveLength(0);
});
it('Use previous/newer posts the shown URL and uses D64-48 with the on-air addendum', async () => {
  store.playout = { show: { id: 'show', name: 'Show', revision: 1 }, channels: { '1': { onAir: [{ itemId: 'item' }] } } } as never;
  const older = copy.fetchedAt - 86400000;
  start({ previous: { fetchedAt: older } });
  button('Use previous image')!.click(); await settle();
  expect(requests[0]).toEqual({ path: 'http://engine.test/api/v1/rundown/media/use-previous', body: { url } });
  expect(ui.toasts.at(-1)?.text).toBe('Away logo: back to the image from 11 Dec 09:10. Use newer image swaps again. The next TAKE shows it.');
  expect(button('Use newer image')).toBeDefined(); // The authoritative response works even without a Media event.
  await unmount(mounted.pop()!); resetUi();
  start({ previous: { fetchedAt: copy.fetchedAt + 86400000 } });
  button('Use newer image')!.click(); await settle();
  expect(ui.toasts.at(-1)?.text).toBe('Away logo: using the newer image from 13 Dec 09:10. The next TAKE shows it.');
});
it.each([
  'Images from device.test:8080 can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.',
  'Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.',
])('approval 403 preserves the D64-35/36 title and warn tone: %s', async title => {
  for (const status of [403, 503]) {
    resetUi();
    configureApi({ fetch: vi.fn(async () => Response.json({ title }, { status })) });
    start({ category: 'lanNotApproved', approvalHost: 'device.test:8080' });
    mounted.push(mount(Dialogs, { target: document.body })); flushSync();
    button('Allow…')!.click(); await settle(); button('Allow device.test:8080')!.click(); await settle();
    expect(ui.toasts.at(-1)).toMatchObject({ text: status === 403 ? title : "Couldn't allow device.test:8080. Try again.", tone: status === 403 ? 'warn' : 'error' });
    await unmount(mounted.pop()!); await unmount(mounted.pop()!);
  }
});
