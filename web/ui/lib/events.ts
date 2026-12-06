// The reconnecting `/ws/events` client (ADR 0128 / ADR-A). Frames go to `onFrame` in order; a
// frame whose `rev` is below the last one seen is dropped here too (the store drops again,
// so a replay after reconnect is harmless). Liveness: a text ping every 5 s, no frame for
// 10 s → `stale`, the socket is closed and reopened with `?since=<lastRev>`. A connect that
// fails is classified by `probe` (503 → the engine is still starting) and retried after 1 s.

import type { EventFrame } from './types.ts';
import type { LinkState } from './store.svelte.ts';

export const PING_INTERVAL_MS = 5000;
export const STALE_AFTER_MS = 10000;
export const RETRY_MS = 1000;

/** The part of `WebSocket` the client uses, so tests can hand it a fake. */
export interface SocketLike {
  send(data: string): void;
  close(): void;
  onopen: ((ev?: unknown) => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: ((ev?: unknown) => void) | null;
  onerror: ((ev?: unknown) => void) | null;
}

export type ProbeResult = 'ok' | 'starting' | 'down';

/** Why the link is in its state (the top bar's words follow this, not the state alone). */
export type LinkReason = 'ok' | 'starting' | 'unreachable' | 'closed' | 'stale' | 'stopped' | 'noUrl';

export interface EventsOptions {
  /** The socket URL for a given `since`; `null` while the engine's origin is unknown. */
  url: (since: number | null) => string | null;
  onFrame: (frame: EventFrame) => void;
  onLink: (state: LinkState, reason: LinkReason) => void;
  /** `new WebSocket(url)` by default. */
  connect?: (url: string) => SocketLike;
  /** Classifies a failed connect (`GET /api/v1/health`): `starting` on 503, `down` on no answer. */
  probe?: () => Promise<ProbeResult>;
}

export class EventsClient {
  private socket: SocketLike | null = null;
  private opened = false;
  private stopped = true;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private staleTimer: ReturnType<typeof setTimeout> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private generation = 0;
  /** The highest `rev` seen; `null` before the first frame. */
  lastRev: number | null = null;
  /** Frames dropped for an old `rev` (tests, diagnostics). */
  dropped = 0;

  constructor(private readonly opts: EventsOptions) {}

  start(): void {
    this.stopped = false;
    this.open();
  }

  stop(): void {
    this.stopped = true;
    this.teardown();
    this.opts.onLink('stopped', 'stopped');
  }

  /** The socket is open and frames are arriving within the stale window. */
  get live(): boolean {
    return this.opened;
  }

  /** Reconnect now (the engine's port or token changed). */
  reconnect(): void {
    if (this.stopped) return;
    this.teardown();
    this.open();
  }

  private open(): void {
    if (this.stopped) return;
    const url = this.opts.url(this.lastRev);
    if (!url) {
      this.opts.onLink('connecting', 'noUrl');
      this.scheduleRetry();
      return;
    }
    const generation = ++this.generation;
    this.opened = false;
    this.opts.onLink('connecting', 'ok');
    let socket: SocketLike;
    try {
      socket = (this.opts.connect ?? defaultConnect)(url);
    } catch {
      this.failed();
      return;
    }
    this.socket = socket;
    socket.onopen = () => {
      if (generation !== this.generation) return;
      this.opened = true;
      this.opts.onLink('live', 'ok');
      this.armStale();
      this.pingTimer = setInterval(() => {
        try {
          socket.send('ping');
        } catch {
          // A closed socket reports through onclose.
        }
      }, PING_INTERVAL_MS);
    };
    socket.onmessage = (ev) => {
      if (generation !== this.generation) return;
      this.armStale();
      const frame = parseFrame(ev.data);
      if (!frame) return;
      if (this.lastRev !== null && frame.rev < this.lastRev) {
        this.dropped += 1;
        return;
      }
      this.lastRev = frame.rev;
      this.opts.onFrame(frame);
    };
    socket.onerror = () => {
      // onclose follows; nothing to do here.
    };
    socket.onclose = () => {
      if (generation !== this.generation) return;
      const wasOpen = this.opened;
      this.teardown();
      if (this.stopped) return;
      if (wasOpen) {
        this.opts.onLink('connecting', 'closed');
        this.scheduleRetry();
      } else {
        this.failed();
      }
    };
  }

  /** A connect that never opened: ask the engine why, then retry. */
  private failed(): void {
    const generation = this.generation;
    const probe = this.opts.probe ?? (() => Promise.resolve<ProbeResult>('down'));
    void probe().then((result) => {
      if (this.stopped || generation !== this.generation) return;
      this.opts.onLink('connecting', result === 'starting' ? 'starting' : 'unreachable');
      this.scheduleRetry();
    });
  }

  private armStale(): void {
    if (this.staleTimer) clearTimeout(this.staleTimer);
    this.staleTimer = setTimeout(() => {
      if (this.stopped) return;
      this.opts.onLink('stale', 'stale');
      this.teardown();
      this.open();
    }, STALE_AFTER_MS);
  }

  private scheduleRetry(): void {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      this.open();
    }, RETRY_MS);
  }

  private teardown(): void {
    this.generation += 1;
    if (this.pingTimer) clearInterval(this.pingTimer);
    if (this.staleTimer) clearTimeout(this.staleTimer);
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.pingTimer = null;
    this.staleTimer = null;
    this.retryTimer = null;
    const socket = this.socket;
    this.socket = null;
    this.opened = false;
    if (socket) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.onerror = null;
      try {
        socket.close();
      } catch {
        // Already closed.
      }
    }
  }
}

function defaultConnect(url: string): SocketLike {
  return new WebSocket(url) as unknown as SocketLike;
}

const KINDS = new Set(['snapshot', 'tally', 'playout', 'show', 'restore', 'autosave', 'health', 'settings']);

/** A text frame → `EventFrame`, or `null` for anything that is not one. */
export function parseFrame(data: unknown): EventFrame | null {
  if (typeof data !== 'string') return null;
  let v: unknown;
  try {
    v = JSON.parse(data);
  } catch {
    return null;
  }
  if (!v || typeof v !== 'object') return null;
  const f = v as Record<string, unknown>;
  if (typeof f.rev !== 'number' || typeof f.kind !== 'string' || !KINDS.has(f.kind)) return null;
  return { rev: f.rev, kind: f.kind as EventFrame['kind'], payload: f.payload };
}
