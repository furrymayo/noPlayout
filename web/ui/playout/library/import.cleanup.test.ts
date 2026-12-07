// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { pickZip } from './import.ts';
it('R15 a new file pick cleans up a cancelled picker even without a cancel event', async () => {
  const first = pickZip(); const old = document.querySelector('input[type=file]');
  expect(old).not.toBeNull();
  const second = pickZip(); expect(document.querySelectorAll('input[type=file]')).toHaveLength(1);
  expect(await first).toBeNull(); expect(old?.isConnected).toBe(false);
  document.querySelector('input[type=file]')!.dispatchEvent(new Event('cancel'));
  expect(await second).toBeNull(); expect(document.querySelector('input[type=file]')).toBeNull();
});
