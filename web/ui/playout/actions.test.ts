import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError, configureApi, resetApi } from '../lib/api.ts';
import { resetStore, store } from '../lib/store.svelte.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import { clearAll, out, report, resetTransport, sendTransport, take } from './actions.ts';
beforeEach(() => { resetUi(); resetStore(); });
afterEach(() => { resetTransport(); resetApi(); vi.useRealTimers(); });

const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
describe('transport dispatch gate', () => {
  it('releases 25 ms after dispatch, never earlier while the answer is pending', async () => {
    vi.useFakeTimers();
    let finish!: () => void;
    const next = vi.fn(async () => {});
    void sendTransport(async (dispatched) => { dispatched(); await new Promise<void>((r) => { finish = r; }); });
    void sendTransport(next);
    await settle();
    expect(next).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(24); expect(next).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1); expect(next).toHaveBeenCalledTimes(1);
    finish();
  });
  it('retains press order through a 300 ms flush but releases before the TAKE answers', async () => {
    vi.useFakeTimers();
    const sent: string[] = [];
    configureApi({ origin: () => 'http://localhost', fetch: async (url) => {
      sent.push(String(url).split('/').at(-1)!);
      return new Promise<Response>(() => {});
    } });
    void sendTransport(async (dispatched) => {
      await new Promise((r) => setTimeout(r, 300));
      return take(dispatched);
    });
    void sendTransport((dispatched) => clearAll(dispatched));
    await vi.advanceTimersByTimeAsync(299); expect(sent).toEqual([]);
    await vi.advanceTimersByTimeAsync(1); expect(sent).toEqual(['take']);
    await vi.advanceTimersByTimeAsync(24); expect(sent).toEqual(['take']);
    await vi.advanceTimersByTimeAsync(1); expect(sent).toEqual(['take', 'clear-all']);
  });
  it('releases an entry with no dispatch or answer at 500 ms, not before', async () => {
    vi.useFakeTimers();
    const next = vi.fn(async () => {});
    void sendTransport(() => new Promise<void>(() => {}));
    void sendTransport(next);
    await vi.advanceTimersByTimeAsync(499); expect(next).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1); expect(next).toHaveBeenCalledTimes(1);
  });
  it('an answer releases the gate before the 500 ms fallback', async () => {
    let finish!: () => void;
    const first = sendTransport(() => new Promise<void>((r) => { finish = r; }));
    const next = vi.fn(async () => {});
    const second = sendTransport(next);
    finish(); await first; await second;
    expect(next).toHaveBeenCalledTimes(1);
  });
  it.each(['show', 'generation'])('drops queued OUT and TAKE when the %s changes during a held flush', async (change) => {
    let finish!: () => void;
    const fetch = vi.fn(async () => new Response('{}', { headers: { 'content-type': 'application/json' } }));
    configureApi({ origin: () => 'http://localhost', fetch });
    const held = sendTransport(() => new Promise<void>((r) => { finish = r; }));
    const queuedOut = sendTransport(() => out({ by: 'layer', channel: '1', layer: 1 }));
    const queuedTake = sendTransport(() => take());
    if (change === 'show') store.document = { id: 'replacement' } as never;
    else store.generation++;
    finish(); await held; await queuedOut; await queuedTake;
    expect(fetch).not.toHaveBeenCalled();
    expect(ui.toasts).toEqual([]);
  });
  it('reset invalidates old queued entries even when the held entry later completes', async () => {
    let finish!: () => void;
    const old = sendTransport(() => new Promise<void>((r) => { finish = r; }));
    const stale = vi.fn(async () => {});
    const queued = sendTransport(stale);
    resetTransport();
    finish(); await old; await queued;
    expect(stale).not.toHaveBeenCalled();
  });
  it('preemption preserves the dispatched gate across repeated clears and drops unsent successors', async () => {
    vi.useFakeTimers();
    const stale = vi.fn(async () => {});
    const firstClear = vi.fn(async () => {});
    const latestClear = vi.fn(async () => {});
    void sendTransport(async (dispatched) => { dispatched(); await new Promise<void>(() => {}); });
    void sendTransport(stale);
    await vi.advanceTimersByTimeAsync(1);
    resetTransport('preempt');
    void sendTransport(firstClear);
    await vi.advanceTimersByTimeAsync(1);
    resetTransport('preempt');
    void sendTransport(latestClear);
    await vi.advanceTimersByTimeAsync(22);
    expect(stale).not.toHaveBeenCalled();
    expect(firstClear).not.toHaveBeenCalled();
    expect(latestClear).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(latestClear).toHaveBeenCalledTimes(1);
  });
  it('preemption releases on the dispatched answer before the 25 ms gap ends', async () => {
    vi.useFakeTimers();
    let finish!: () => void;
    void sendTransport(async (dispatched) => { dispatched(); await new Promise<void>((r) => { finish = r; }); });
    await vi.advanceTimersByTimeAsync(1);
    resetTransport('preempt');
    const clear = vi.fn(async () => {});
    void sendTransport(clear);
    await settle();
    expect(clear).not.toHaveBeenCalled();
    finish(); await settle();
    expect(clear).toHaveBeenCalledTimes(1);
  });
  it('preemption releases unsent preparation immediately and invalidates its dispatch guard', async () => {
    vi.useFakeTimers();
    let finish!: () => void;
    const expired = vi.fn();
    const stale = vi.fn();
    const held = sendTransport(async (_dispatched, current) => {
      await new Promise<void>((r) => { finish = r; });
      if (current()) stale();
    }, expired);
    resetTransport('preempt');
    const clear = vi.fn(async () => {});
    await sendTransport(clear);
    expect(clear).toHaveBeenCalledTimes(1);
    finish(); await held;
    await vi.advanceTimersByTimeAsync(1000);
    expect(stale).not.toHaveBeenCalled();
    expect(expired).not.toHaveBeenCalled();
  });
  it('reset isolates the next test even when an earlier entry never answers', async () => {
    void sendTransport(() => new Promise<void>(() => {}));
    const stale = vi.fn(async () => {});
    void sendTransport(stale);
    resetTransport();
    const fresh = vi.fn(async () => {});
    await sendTransport(fresh);
    expect(fresh).toHaveBeenCalledTimes(1);
    expect(stale).not.toHaveBeenCalled();
  });
});
describe('Playout error boundaries', () => {
  it('never shows exception internals to the operator', () => {
    report(new Error('/private/internal/path: {"debug":true}'));
    expect(ui.toasts).toHaveLength(1);
    expect(ui.toasts[0]!.text).not.toMatch(/private|debug|Error:/);
  });
  it('silently drops responses from a retired engine generation', () => {
    report(new ApiError({ route: 'itemCue', status: 0, title: 'stale', kind: 'stale' }));
    expect(ui.toasts).toEqual([]);
  });
});
