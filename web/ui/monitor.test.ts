import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  MonitorClient,
  type MonitorSocket,
  NEXT,
  NO_SIGNAL,
  type Picture,
  PictureState,
  type PreviewState,
  monitorUrl,
  parseStateFrame,
} from './monitor.ts';

class FakeSocket implements MonitorSocket {
  binaryType = 'blob';
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  sent: string[] = [];
  closed = false;
  constructor(readonly url: string) {}
  send(value: string) {
    this.sent.push(value);
  }
  close() {
    this.closed = true;
  }
}

const tick = () => new Promise<void>((r) => setTimeout(r, 0));

describe('monitorUrl', () => {
  it('builds the program route with the token in the query', () => {
    expect(monitorUrl({ origin: 'ws://127.0.0.1:8686', channel: '1', token: 'abc' })).toBe(
      'ws://127.0.0.1:8686/ws/monitor/1/program?token=abc',
    );
    expect(monitorUrl({ origin: 'http://127.0.0.1:8686', channel: 'main', source: 'preview', token: null })).toBe(
      'ws://127.0.0.1:8686/ws/monitor/main/preview',
    );
  });
});

describe('MonitorClient', () => {
  function start(onFrame: (b: ArrayBuffer) => Promise<void> | void = () => {}) {
    const sockets: FakeSocket[] = [];
    const timers: (() => void)[] = [];
    const noSignal: number[] = [];
    const client = new MonitorClient({
      origin: 'ws://127.0.0.1:8686',
      channel: '1',
      token: 't',
      onFrame,
      onNoSignal: () => noSignal.push(1),
      connect: (url) => {
        const s = new FakeSocket(url);
        sockets.push(s);
        return s;
      },
      setTimer: (f) => {
        timers.push(f);
        return timers.length;
      },
      clearTimer: () => {},
    });
    return { client, sockets, timers, noSignal };
  }

  it('sends "next" only after the frame has been drawn (one in flight)', async () => {
    let release!: () => void;
    const drawn: number[] = [];
    const { sockets } = start(
      (b) =>
        new Promise<void>((r) => {
          drawn.push(b.byteLength);
          release = r;
        }),
    );
    const s = sockets[0];
    expect(s.binaryType).toBe('arraybuffer');
    s.onopen?.();
    s.onmessage?.({ data: new ArrayBuffer(5) });
    await tick();
    expect(drawn).toEqual([5]);
    expect(s.sent).toEqual([]);
    release();
    await tick();
    expect(s.sent).toEqual([NEXT]);
  });

  it('reports no_signal text and ignores other text', async () => {
    const { sockets, noSignal } = start();
    const s = sockets[0];
    s.onmessage?.({ data: NO_SIGNAL });
    s.onmessage?.({ data: '{"state":"other"}' });
    await tick();
    expect(noSignal).toEqual([1]);
    expect(s.sent).toEqual([]);
  });

  it('reports the preview state frames (ADR 0124 §3) through onState, never as no_signal', async () => {
    const sockets: FakeSocket[] = [];
    const states: PreviewState[] = [];
    const noSignal: number[] = [];
    new MonitorClient({
      origin: 'ws://127.0.0.1:8686',
      channel: '1',
      source: 'preview',
      token: 't',
      onFrame: () => {},
      onNoSignal: () => noSignal.push(1),
      onState: (s) => states.push(s),
      connect: (url) => {
        const s = new FakeSocket(url);
        sockets.push(s);
        return s;
      },
    });
    const s = sockets[0];
    expect(s.url).toContain('/ws/monitor/1/preview?token=t');
    s.onmessage?.({ data: '{"state":"restarting"}' });
    s.onmessage?.({ data: ' {"state":"ok"} ' });
    s.onmessage?.({ data: '{"state":"unavailable"}' });
    s.onmessage?.({ data: '{"state":"no_signal"}' });
    s.onmessage?.({ data: 'not json' });
    await tick();
    expect(states).toEqual(['restarting', 'ok', 'unavailable']);
    expect(noSignal).toEqual([1]);
    expect(s.sent).toEqual([]);
  });

  it('parseStateFrame accepts only the three known states', () => {
    expect(parseStateFrame('{"state":"ok"}')).toBe('ok');
    expect(parseStateFrame('{"state":"no_signal"}')).toBeNull();
    expect(parseStateFrame('{"state":1}')).toBeNull();
    expect(parseStateFrame('[]')).toBeNull();
    expect(parseStateFrame('{')).toBeNull();
  });

  it('reconnects after close and stops after close()', async () => {
    const { client, sockets, timers } = start();
    sockets[0].onclose?.();
    expect(timers).toHaveLength(1);
    timers[0]();
    expect(sockets).toHaveLength(2);
    client.close();
    expect(sockets[1].closed).toBe(true);
    sockets[1].onclose?.();
    timers.forEach((t) => t());
    expect(sockets).toHaveLength(2);
  });

  it('ignores late state, close and binary messages from a retired socket', async () => {
    const seen: number[] = [];
    const { client, sockets, timers, noSignal } = start(() => { seen.push(1); });
    const retired = sockets[0]!;
    retired.onclose?.(); timers[0]!();
    retired.onmessage?.({ data: NO_SIGNAL });
    retired.onmessage?.({ data: new ArrayBuffer(1) });
    retired.onclose?.();
    await tick(); expect(seen).toEqual([]); expect(noSignal).toEqual([]); expect(timers).toHaveLength(1);
    client.close(); sockets[1]!.onmessage?.({ data: new ArrayBuffer(1) }); await tick(); expect(seen).toEqual([]);
  });

  it('still answers "next" when drawing fails, so the stream never stalls', async () => {
    const { client, sockets } = start(() => {
      throw new Error('decode failed');
    });
    const s = sockets[0];
    s.onmessage?.({ data: new ArrayBuffer(3) });
    await tick();
    expect(s.sent).toEqual([NEXT]);
    expect(client.drawErrors).toBe(1);
    expect(client.frames).toBe(1);
  });
});

describe('PictureState (UI.md rev 4.1 §2.2)', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  function start() {
    const seen: Picture[] = [];
    const state = new PictureState({ onChange: (s) => seen.push(s), connectingMs: 3000 });
    return { state, seen };
  }

  it('says connecting for 3 s, then no picture', () => {
    const { state, seen } = start();
    expect(state.state).toBe('connecting');
    vi.advanceTimersByTime(2999);
    expect(state.state).toBe('connecting');
    expect(seen).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(state.state).toBe('no-picture');
    expect(seen).toEqual(['no-picture']);
  });

  it('a frame within 3 s shows the picture and cancels the timer', () => {
    const { state, seen } = start();
    vi.advanceTimersByTime(1000);
    state.frame();
    expect(state.state).toBe('picture');
    vi.advanceTimersByTime(5000);
    expect(state.state).toBe('picture');
    expect(seen).toEqual(['picture']);
  });

  it('no_signal after a picture goes straight to no picture; a lost socket restarts the 3 s', () => {
    const { state, seen } = start();
    state.frame();
    state.noSignal();
    expect(state.state).toBe('no-picture');
    state.frame();
    state.disconnected();
    expect(state.state).toBe('connecting');
    vi.advanceTimersByTime(3000);
    expect(state.state).toBe('no-picture');
    expect(seen).toEqual(['picture', 'no-picture', 'picture', 'connecting', 'no-picture']);
  });

  it('reconnect attempts while already waiting do not re-arm the window', () => {
    const { state, seen } = start();
    vi.advanceTimersByTime(2000);
    state.disconnected();
    vi.advanceTimersByTime(1000);
    expect(state.state).toBe('no-picture');
    state.disconnected();
    expect(state.state).toBe('no-picture');
    expect(seen).toEqual(['no-picture']);
  });

  it('close() stops the timer', () => {
    const { state, seen } = start();
    state.close();
    vi.advanceTimersByTime(10_000);
    expect(state.state).toBe('connecting');
    expect(seen).toEqual([]);
  });
});
