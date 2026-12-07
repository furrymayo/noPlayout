import { expect, it } from 'vitest';
import showMenu from './ShowMenu.svelte?raw';
import topBar from './TopBar.svelte?raw';
import toasts from './Toasts.svelte?raw';
it('shell count and accessibility words come from the wording inventory', () => {
  expect(showMenu).not.toContain("'graphics are'");
  expect(showMenu).toContain('W.ON_AIR_COUNT');
  expect(topBar).not.toContain('aria-label="Mode"');
  expect(topBar).toContain('W.MODE_LABEL');
  expect(toasts).not.toContain('aria-label="Dismiss"');
  expect(toasts).toContain('W.TOAST_DISMISS');
});
