import { describe, expect, it } from 'vitest';
import { checkedSummary, copyUrl, fieldMedia, mediaHealthNote, mediaStatus, mediaTags, normalizeWebAddress, onAirLine, typedHost } from './media.ts';
import { mediaHealthError, mediaHealthNoWarning, mediaHealthWarn } from './__fixtures__/engine-wire.ts';
import type { MediaEntry } from './types.ts';
const url = 'https://example.test/image.png';
const image: MediaEntry = { url, state: 'notSaved', category: null, copy: null, checkedAt: null, previous: null, approvalHost: null, blanked: false, changedAtOpen: false, large: false, items: ['one'], fields: [{ item: 'one', key: 'logo', onAir: null }], pinLimit: false };
describe('media edge mapping', () => {
  it('carries engine-produced Health warning tones through presentation', () => {
    const error = mediaHealthError.playout.instances[0]!;
    const warn = mediaHealthWarn.playout.instances[0]!;
    expect(mediaHealthNote(error.warning, error.warningTone)).toEqual({ text: `● ! ${error.warning}`, tone: 'error' });
    expect(mediaHealthNote(warn.warning, warn.warningTone)).toEqual({ text: warn.warning, tone: 'warn' });
    expect(mediaHealthNoWarning.playout.instances[0]).not.toHaveProperty('warningTone');
  });
  it.each([
    ['none', 'copy', null, 'D64-79', 'On air it shows no image. The next TAKE shows the saved copy.'],
    ['none', 'web', null, 'D64-80', 'On air it shows no image. The next TAKE loads the image from the web.'],
    ['copy', 'none', null, 'D64-52', 'On air it keeps the image it went on with. The next TAKE shows no image.'],
    ['web', 'none', null, 'D64-52', 'On air it keeps the image it went on with. The next TAKE shows no image.'],
    ['web', 'copy', null, 'D64-51', 'On air it loaded the image from the web. The next TAKE uses the saved copy.'],
    ['copy', 'copy', new Date(2026, 11, 12, 9, 10).getTime(), 'D64-50', 'On air it keeps the image from 12 Dec 09:10. The next TAKE shows the new one.'],
    ['copy', 'copy', null, 'D64-53', 'On air it keeps the image it went on with. The next TAKE shows the new one.'],
    ['copy', 'web', null, 'D64-53', 'On air it keeps the image it went on with. The next TAKE shows the new one.'],
    ['web', 'web', null, 'D64-53', 'On air it keeps the image it went on with. The next TAKE shows the new one.'],
  ] as const)('%s → %s (%s) selects %s and its line-2 tone', (held, next, heldFetchedAt, _id, text) => {
    const hold = { held, next, heldFetchedAt };
    expect(onAirLine(hold)).toBe(text);
    expect(mediaStatus(image, hold)).toMatchObject({ second: text, secondTone: held === 'none' ? 'error' : null });
  });
  it('has no on-air line or line-2 tone without a hold', () => {
    expect(onAirLine(null)).toBeNull();
    expect(mediaStatus(image)).toMatchObject({ second: null, secondTone: null });
  });
  it.each([
    [0, 0, 2, 'Checked 12 web images: 2 not saved for offline.'],
    [1, 0, 2, 'Checked 12 web images: 1 changed, 2 not saved for offline.'],
    [1, 3, 2, "Checked 12 web images: 1 changed, 3 can't be loaded (saved copies kept), 2 not saved for offline."],
  ])('D64-74 follows changed and failed-copy clauses (%s/%s/%s)', (changed, failedKeptCopy, notSaved, text) => {
    expect(checkedSummary({ trigger: 'checkAll', total: 12, saved: 10, blanked: 0, changed, failedKeptCopy, notSaved })).toBe(text);
  });
  it.each([
    ['http://nas.local./x.png', 'nas.local:80'],
    ['https://NAS.Local.:8443/x.png', 'nas.local:8443'],
  ])('uses the typed-host approval variant for %s (D64-29, not D64-31)', (url, approvalHost) => {
    expect(typedHost(url)).toBe(approvalHost.toLowerCase());
  });
  it('keeps host controls and strips exactly one trailing dot', () => {
    expect(typedHost('http://nas.local/x.png')).toBe('nas.local:80');
    expect(typedHost('http://[::ffff:10.0.0.5]/x.png')).toBe('[::ffff:a00:5]:80');
    expect(typedHost('http://nas.local../x.png')).toBe('nas.local.:80');
    expect(typedHost('not a URL')).toBeNull();
  });
  it('matches authoritative item/key, never another field with the same stale URL', () => {
    expect(fieldMedia([image], 'one', 'logo', url)).toBe(image);
    expect(fieldMedia([image], 'one', 'other', url)).toBeNull();
    expect(fieldMedia([image], 'other', 'logo', url)).toBeNull();
    expect(fieldMedia([image], 'one', 'logo', 'https://elsewhere.test/new.png')).toBeNull();
    expect(fieldMedia([{ ...image, fields: undefined } as unknown as MediaEntry], 'one', 'logo', 'HTTPS://EXAMPLE.TEST/image.png')).not.toBeNull();
  });
  it('normalizes WHATWG http(s) only, including mixed case and default ports', () => {
    expect(normalizeWebAddress('HTTPS://EXAMPLE.TEST:443/image.png')).toBe(url);
    for (const v of ['assets/logo.png', 'data:image/png,a', 'ftp://example.test/a', '', null]) expect(normalizeWebAddress(v)).toBeNull();
  });
  it('copy URLs are strictly content-addressed on the engine origin only', () => {
    const path = `/media/${'a'.repeat(64)}.png`;
    expect(copyUrl(path, 'http://engine.test')).toBe(`http://engine.test${path}`);
    for (const v of [url, '//example.test/a', '/media/../image.png', `${path}?url=${url}`, `${path}#x`, '/media/a.png']) expect(copyUrl(v, 'http://engine.test')).toBeNull();
    expect(copyUrl(path, null)).toBeNull();
  });
  it('row tag worst wins, one hover line per field, no tag for a kept copy or changed image', () => {
    const red = { ...image, category: 'blockedAddress' as const, blanked: true, fields: [{ item: 'one', key: 'home', onAir: null }] };
    const label = (_item: string, key: string) => key === 'home' ? 'Home logo' : 'Away logo';
    const tag = mediaTags([image, red], label).get('one');
    expect(tag?.tone).toBe('error');
    expect(tag?.hover).toBe("Away logo isn't saved for offline. On air it loads from the web.\nHome logo won't show on air: noPlayout doesn't load images from this address.");
    expect(mediaTags([image], label).get('one')?.tone).toBe('warn');
    const copy = { src: `/media/${'a'.repeat(64)}.png`, mediaType: 'png' as const, bytes: 2, width: 1, height: 1, fetchedAt: 1 };
    expect(mediaTags([{ ...image, state: 'unreachableUsingCopy', copy }, { ...image, state: 'saved', changedAtOpen: true, copy }], label).size).toBe(0);
  });
});
