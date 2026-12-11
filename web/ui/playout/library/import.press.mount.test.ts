// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { resetUi } from '../../lib/ui.svelte.ts';
import { playout as W } from '../../wording/playout.ts';
import Playout from '../Playout.svelte';
import { resetTransport } from '../actions.ts';
import { resetView } from '../view.svelte.ts';
import { configureImport, runImport } from './import.ts';
import { resetLibrary } from './library.svelte.ts';

let instance: ReturnType<typeof mount> | undefined;
afterEach(async () => {
  if (instance) await unmount(instance);
  instance = undefined;
  resetApi(); resetStore(); resetUi(); resetLibrary(); resetView(); resetTransport();
  configureImport({}); vi.restoreAllMocks(); document.body.innerHTML = '';
});

it('an import press during the read/upload does not open another picker', async () => {
  resetStore();
  store.document = { schemaVersion: 2, variables: [], id: 'show', name: 'Show', groups: [], items: [], dataSources: [], takeIdKeys: [] };
  instance = mount(Playout, { target: document.body }); flushSync();
  const button = [...document.querySelectorAll('button')].find(b => b.textContent === W.EMPTY_IMPORT)!;
  expect(button).toBeDefined();
  const file = new File(['zip'], 'graphic.zip');
  let rejectRead!: (reason: unknown) => void;
  vi.spyOn(file, 'slice').mockReturnValue({ arrayBuffer: () => new Promise((_, reject) => { rejectRead = reject; }) } as Blob);
  const pending = runImport(file);
  try {
    await Promise.resolve();
    button.click(); flushSync();
    expect(document.querySelector('input[type=file]')).toBeNull();
  } finally {
    rejectRead(new TypeError('read failed'));
    await pending;
  }
  // The guard releases on failure, so a later press still opens the unchanged picker.
  button.click(); flushSync();
  const input = document.querySelector('input[type=file]');
  expect(input).not.toBeNull();
  input!.dispatchEvent(new Event('cancel'));
  await Promise.resolve();
});
