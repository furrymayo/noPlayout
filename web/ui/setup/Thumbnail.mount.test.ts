// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { resetStore, store } from '../lib/store.svelte.ts';
import TestThumbnail from './TestThumbnail.svelte';
const clients = vi.hoisted(() => [] as { closed: boolean }[]);
vi.mock('../monitor.ts', async (importOriginal) => ({ ...(await importOriginal<object>()), MonitorClient: class { closed = false; constructor() { clients.push(this); } close() { this.closed = true; } } }));
let instance: ReturnType<typeof mount>;
afterEach(() => { if (instance) unmount(instance); resetStore(); clients.length = 0; vi.useRealTimers(); });
it('closes hidden thumbnails, reconnects visible ones and follows token changes', () => {
  document.body.innerHTML = ''; Object.defineProperty(document, 'hidden', { value: false, configurable: true });
  store.engine.origin = 'http://localhost'; store.engine.token = 'old-test';
  instance = mount(TestThumbnail, { target: document.body, props: { channelId: '1', channelName: 'Main' } }); flushSync(); expect(clients).toHaveLength(1);
  Object.defineProperty(document, 'hidden', { value: true, configurable: true }); document.dispatchEvent(new Event('visibilitychange')); flushSync(); expect(clients[0]!.closed).toBe(true);
  Object.defineProperty(document, 'hidden', { value: false, configurable: true }); document.dispatchEvent(new Event('visibilitychange')); flushSync(); expect(clients).toHaveLength(2);
  store.engine.token = 'rotated-test'; flushSync(); expect(clients[1]!.closed).toBe(true); expect(clients).toHaveLength(3);
});
it('after three seconds says No picture rather than Connecting forever', () => {
  vi.useFakeTimers(); document.body.innerHTML = ''; store.engine.origin = 'http://localhost';
  instance = mount(TestThumbnail, { target: document.body, props: { channelId: '1', channelName: 'Main' } }); flushSync();
  vi.advanceTimersByTime(3000); flushSync(); expect(document.body.textContent).toContain("No picture from Main's renderer");
});
