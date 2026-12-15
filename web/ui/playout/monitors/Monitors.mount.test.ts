// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetStore, store } from '../../lib/store.svelte.ts';
import type { OnAirEntry } from '../../lib/types.ts';
import Monitors from './Monitors.svelte';
import { resetTab } from './channel.svelte.ts';

class Socket {
  static all: Socket[] = [];
  binaryType = ''; onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null; onerror: (() => void) | null = null;
  closed = false; sent: string[] = [];
  constructor(readonly url: string) { Socket.all.push(this); }
  close() { this.closed = true; } send(s: string) { this.sent.push(s); }
}
let instance: ReturnType<typeof mount> | null;
const onAir: OnAirEntry = { takeSeq: 1, layer: 3, instanceId: 'i', generation: 1, label: '11 L3 · #23 Mitchell', graphicName: 'Lower third', itemId: 'i11', takeId: 11, phase: 'loaded', step: 1, stepCount: 1, atEnd: true, journalLen: 1 };
function seed() {
  resetStore(); resetTab(); Socket.all = [];
  store.engine.origin = 'http://localhost:8686'; store.engine.token = 'fixture';
  store.settings.document = { channels: [{ id: '1', name: 'Main' }, { id: '2', name: 'Video Board' }] } as never;
  store.playout = { rev: 1, serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [], show: { id: 's', name: 'Show', revision: 1 }, selected: null, tally: [], pending: {}, autosave: { state: 'saved' },
    channels: { '1': { renderer: 'active', onAir: [onAir], cued: { itemId: 'i12', takeId: 12, name: 'L3 · #11 Carter', layer: 3, phase: 'loaded' } }, '2': { renderer: 'active', onAir: [] } } };
}
function show() { instance = mount(Monitors, { target: document.body }); flushSync(); }
const preview = () => document.querySelector('[data-testid="preview-monitor"]') as HTMLElement;
const program = () => document.querySelector('[data-testid="program-monitor"]') as HTMLElement;
beforeEach(() => { Object.defineProperty(document, 'hidden', { configurable: true, value: false }); vi.useFakeTimers(); vi.stubGlobal('WebSocket', Socket); document.body.innerHTML = ''; seed(); });
afterEach(() => { if (instance) unmount(instance); instance = null; vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); });

describe('visible monitor pair', () => {
  it('names the cue and replacement; two sockets only; tab switching closes the old pair', () => {
    show(); expect(Socket.all).toHaveLength(2);
    expect(preview().textContent).toContain('12'); expect(preview().textContent).toContain('L3 · #11 Carter');
    expect(preview().textContent).toContain('Takes to Layer 3 · replaces 11 L3 · #23 Mitchell on air');
    expect(program().textContent).toContain('PROGRAM'); expect(program().textContent).toContain('Main');
    (document.querySelectorAll('[role="tab"]')[1] as HTMLButtonElement).click(); flushSync();
    expect(Socket.all).toHaveLength(4); expect(Socket.all.slice(0, 2).every((s) => s.closed)).toBe(true);
    expect(Socket.all.slice(2).every((s) => s.url.includes('/2/'))).toBe(true);
    expect(preview().textContent).toContain('Nothing cued');
  });
  it('a changed engine generation retires both monitor sockets even with an unchanged origin', () => {
    show(); store.generation++; flushSync();
    expect(Socket.all).toHaveLength(4); expect(Socket.all.slice(0, 2).every((s) => s.closed)).toBe(true);
  });
  it('preview state frames preserve the header and show the exact restarting words', () => {
    show(); const s = Socket.all.find((s) => s.url.includes('/preview'))!;
    s.onmessage?.({ data: '{"state":"restarting"}' }); flushSync();
    expect(preview().textContent).toContain('⟳ Preview restarting…');
    expect(preview().textContent).toContain('Usually a few seconds. Air is not affected; TAKE still works.');
    expect(preview().textContent).toContain('L3 · #11 Carter');
    s.onmessage?.({ data: '{"state":"unavailable","reason":"off"}' }); flushSync();
    // Usopp t_dbdb3595 #4769: air reassurance first, then the way back, on two lines.
    const lines = [...preview().querySelectorAll('.overlay .plain')].map((e) => e.textContent);
    expect(lines).toEqual(['Preview is off · Air is not affected.', 'Turn it on in Settings → General.']);
    expect(preview().textContent).not.toContain('Preview unavailable');
    s.onmessage?.({ data: '{"state":"unavailable"}' }); flushSync(); expect(preview().textContent).toContain('Preview unavailable');
    s.onmessage?.({ data: '{"state":"ok"}' }); flushSync(); expect(preview().dataset.overlay).toBe('');
  });
  it('program has a 3 s connecting window; cannot-draw wins over cold restoration', async () => {
    show(); expect(program().textContent).toContain("Connecting to Main's renderer…");
    await vi.advanceTimersByTimeAsync(3000); flushSync(); expect(program().textContent).toContain("No picture from Main's renderer");
    store.health = { channels: [{ id: '1', recovery: { cantDraw: true, restoring: true, standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 }, instances: [], pages: [] } }] } as never; flushSync();
    expect(program().querySelector('[data-testid="cant-draw"]')).not.toBeNull();
    expect(program().querySelector('[data-testid="cold-restore"]')).toBeNull();
    expect(program().querySelector('.overlay')).toBeNull();
  });
  it.each(['tab', 'hidden'])('does not paint a decode that finishes after retirement by %s', async (reason) => {
    let finish!: (bitmap: ImageBitmap) => void;
    const drawn = vi.fn(); const close = vi.fn();
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage: drawn } as never);
    vi.stubGlobal('createImageBitmap', () => new Promise<ImageBitmap>((r) => { finish = r; }));
    show(); Socket.all.find((s) => s.url.includes('/preview'))!.onmessage?.({ data: new ArrayBuffer(1) });
    if (reason === 'tab') (document.querySelectorAll('[role="tab"]')[1] as HTMLButtonElement).click();
    else {
      Object.defineProperty(document, 'hidden', { configurable: true, value: true }); document.dispatchEvent(new Event('visibilitychange'));
    }
    flushSync();
    finish({ width: 480, height: 270, close } as ImageBitmap);
    await vi.advanceTimersByTimeAsync(0); flushSync();
    expect(drawn).not.toHaveBeenCalled(); expect(close).toHaveBeenCalledOnce();
    vi.restoreAllMocks();
  });

  it('hidden closes sockets and clears stale picture state before reconnect; unmount closes the pair', () => {
    show(); const s = Socket.all.find((s) => s.url.includes('/preview'))!;
    s.onmessage?.({ data: '{"state":"unavailable"}' }); flushSync();
    Object.defineProperty(document, 'hidden', { configurable: true, value: true }); document.dispatchEvent(new Event('visibilitychange')); flushSync();
    expect(Socket.all.every((s) => s.closed)).toBe(true);
    Object.defineProperty(document, 'hidden', { configurable: true, value: false }); document.dispatchEvent(new Event('visibilitychange')); flushSync();
    expect(Socket.all).toHaveLength(4); expect(preview().dataset.state).not.toBe('unavailable');
    expect(program().dataset.picture).toBe('connecting');
    unmount(instance!); instance = null; expect(Socket.all.every((s) => s.closed)).toBe(true);
  });
});
