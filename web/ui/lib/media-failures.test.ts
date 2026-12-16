// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from './api.ts';
import { allowWebImage, checkAllWebImages, refreshWebImage, usePreviousImage } from './media.svelte.ts';
import { resetStore, store } from './store.svelte.ts';
import { closeDialog, resetUi, ui } from './ui.svelte.ts';
import type { MediaEntry } from './types.ts';

const entry: MediaEntry = { url: 'https://example.test/logo.png', state: 'saved', category: null, copy: null, checkedAt: null, previous: { fetchedAt: 1 }, approvalHost: 'device.test:8080', blanked: false, changedAtOpen: false, large: false, pinLimit: false, items: ['item'], fields: [{ item: 'item', key: 'logo', onAir: null }] };
const actions = ['refresh', 'previous', 'newer', 'checkAll', 'allow'] as const;
type Action = typeof actions[number];
async function run(action: Action) {
  if (action === 'refresh') await refreshWebImage(entry, 'Away logo', 'item');
  else if (action === 'previous' || action === 'newer') await usePreviousImage({ ...entry, previous: { fetchedAt: action === 'newer' ? 2 : 0 } }, 'Away logo', 'item');
  else if (action === 'checkAll') await checkAllWebImages();
  else {
    const pending = allowWebImage(entry, 'Away logo');
    closeDialog(ui.dialogs[0]!.id, { button: 'allow' });
    await pending;
  }
}
function failureToast(action: Action) { return ui.toasts.slice(action === 'checkAll' ? 1 : 0); }
const fallback = (action: Action) => action === 'refresh' ? "Couldn't refresh Away logo. Try again."
  : action === 'previous' || action === 'newer' ? "Couldn't switch the image for Away logo. Try again."
  : action === 'checkAll' ? "Couldn't start checking web images. Try again." : "Couldn't allow device.test:8080. Try again.";
beforeEach(() => {
  resetStore(); resetUi(); resetApi();
  store.engine.token = 'fixture-launch'; store.media = { media: [entry], notSaved: 1 };
  configureApi({ origin: () => 'http://engine.test' });
});
it('Allow at the device cap toasts D64-72 alone in the error tone', async () => {
  const title = 'noPlayout already allows images from 64 devices on your network, the most it keeps. Remove one in ⚙ Settings → General → Images from your network, then try again.';
  configureApi({ fetch: vi.fn(async () => Response.json({ title, kind: 'invalid' }, { status: 422 })) });
  await run('allow');
  expect(failureToast('allow')).toEqual([expect.objectContaining({ text: title, tone: 'error' })]);
});

for (const action of actions) {
  it.each([[404, 'notFound'], [409, 'conflict'], [422, 'invalid']] as const)(`${action}: refusal %s/%s shows the engine title with the right prefix`, async (status, kind) => {
    const title = "There's no other saved image of this web address to switch to. The current one stays in use.";
    configureApi({ fetch: vi.fn(async () => Response.json({ title, kind }, { status })) });
    await run(action);
    expect(failureToast(action)).toEqual([expect.objectContaining({ text: ['checkAll', 'allow'].includes(action) ? title : `Away logo: ${title}`, tone: 'error' })]);
  });
  it.each(['unreachable', 'stopped', '500', '503', '503-invalid', ...(action === 'allow' ? [] : ['403'])])(`${action}: %s uses its action-specific fallback`, async mode => {
    configureApi({ origin: () => mode === 'stopped' ? null : 'http://engine.test', fetch: vi.fn(async () => {
      if (mode === 'unreachable') throw new TypeError('offline');
      return Response.json({ title: 'Not a refusal title', ...(mode === '503-invalid' ? { kind: 'invalid' } : {}) }, { status: Number(mode.split('-')[0]) });
    }) });
    await run(action);
    expect(failureToast(action)).toEqual([expect.objectContaining({ text: fallback(action), tone: 'error' })]);
  });
  it.each(['stale', 'busy', 'tokenRequired'])(`${action}: %s stays silent`, async mode => {
    let generation = 0;
    configureApi({ generation: () => generation, fetch: vi.fn(async () => {
      if (mode === 'stale') generation++;
      return Response.json({ title: 'Handled elsewhere', kind: mode }, { status: mode === 'tokenRequired' ? 401 : 409 });
    }) });
    await run(action);
    expect(failureToast(action)).toEqual([]);
  });
}
it.each([
  'Images from device.test:8080 can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.',
  'Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.',
])('Allow + 403 shows the engine D64-35/36 title with warn tone, not the fallback: %s', async title => {
  configureApi({ fetch: vi.fn(async () => Response.json({ title }, { status: 403 })) });
  await run('allow');
  expect(failureToast('allow')).toEqual([expect.objectContaining({ text: title, tone: 'warn' })]);
  expect(ui.toasts.at(-1)?.text).not.toBe(fallback('allow'));
});
