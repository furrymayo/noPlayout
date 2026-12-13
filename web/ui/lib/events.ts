// Events v2: server heartbeat frames during idle periods, 15 s silence -> reconnect
// with the last consumed revision. Only a successful WebSocket upgrade establishes readiness.

import type { EventFrame } from './types.ts';
import type { LinkState } from './store.svelte.ts';

export const STALE_AFTER_MS = 15000;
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

/** Why the link is in its state (the top bar's words follow this, not the state alone). */
export type LinkReason = 'ok' | 'starting' | 'unreachable' | 'closed' | 'stale' | 'stopped' | 'noUrl' | 'tokenRequired';

export interface EventsOptions {
  /** The socket URL for a given `since`; `null` while the engine's origin is unknown. */
  url: (since: number | null) => string | null;
  onFrame: (frame: EventFrame) => void;
  onLink: (state: LinkState, reason: LinkReason) => void;
  /** `new WebSocket(url)` by default. */
  connect?: (url: string) => SocketLike;
  /** After three opaque upgrade failures, a bounded authenticated read classifies 401.
   * Repeat every third failure while tokenRequired or HTTP/probe-diagnosed unreachable.
   * A GET never establishes readiness. */
  probeAuth?: () => Promise<'tokenRequired' | 'unreachable' | 'unknown'>;
}

export class EventsClient {
  private socket: SocketLike | null = null;
  private opened = false;
  private stopped = true;
  private everOpened = false;
  private failedUpgrades = 0;
  private tokenRequired = false;
  private unreachable = false;
  private credentialSent = false;
  private epoch: string | null = null;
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
    this.failedUpgrades = 0;
    this.tokenRequired = false;
    this.unreachable = false;
    this.teardown();
    this.open();
  }

  /** Keep opaque upgrade failures consistent with a current authenticated HTTP 401. */
  noteTokenRequired(): void {
    this.tokenRequired = true;
    this.unreachable = false;
  }

  /** A current HTTP failure disproves a previously diagnosed credential-only failure. */
  noteUnreachable(): void {
    if (this.stopped) return;
    this.tokenRequired = false;
    this.unreachable = true;
    this.opts.onLink('connecting', 'unreachable');
  }

  private open(): void {
    if (this.stopped) return;
    const url = this.opts.url(this.lastRev);
    if (!url) {
      this.opts.onLink('connecting', 'noUrl');
      this.scheduleRetry();
      return;
    }
    this.credentialSent = !!new URL(url).searchParams.get('token');
    const generation = ++this.generation;
    this.opened = false;
    this.opts.onLink('connecting', this.tokenRequired ? 'tokenRequired' : this.unreachable ? 'unreachable' : 'ok');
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
      this.everOpened = true;
      this.failedUpgrades = 0;
      this.tokenRequired = false;
      this.unreachable = false;
      this.opts.onLink('live', 'ok');
      this.armStale();
    };
    socket.onmessage = (ev) => {
      if (generation !== this.generation) return;
      const frame = parseFrame(ev.data);
      if (!frame) return;
      this.tokenRequired = false;
      this.unreachable = false;
      this.armStale();
      if (frame.epoch !== this.epoch) {
        this.epoch = frame.epoch;
        this.lastRev = null;
      }
      if (frame.kind === 'heartbeat') {
        this.opts.onFrame(frame);
        return;
      }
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

  /** Browser upgrade status is opaque; authenticated GETs classify failures, never readiness. */
  private failed(): void {
    if (this.stopped) return;
    this.failedUpgrades += 1;
    this.opts.onLink('connecting', this.tokenRequired ? 'tokenRequired' : this.unreachable || this.everOpened ? 'unreachable' : 'starting');
    if (this.credentialSent && this.opts.probeAuth &&
        (this.failedUpgrades === 3 || ((this.tokenRequired || this.unreachable) && this.failedUpgrades % 3 === 0))) {
      const generation = this.generation;
      void this.opts.probeAuth().catch(() => 'unknown' as const).then(reason => {
        if (this.stopped || generation !== this.generation) return;
        if (reason === 'tokenRequired') {
          this.tokenRequired = true;
          this.unreachable = false;
          this.opts.onLink('connecting', 'tokenRequired');
        } else if (reason === 'unreachable') this.noteUnreachable();
        this.scheduleRetry();
      });
    } else this.scheduleRetry();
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
    if (this.staleTimer) clearTimeout(this.staleTimer);
    if (this.retryTimer) clearTimeout(this.retryTimer);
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

const KINDS = new Set(['snapshot', 'tally', 'playout', 'show', 'restore', 'autosave', 'health', 'settings', 'channels', 'heartbeat', 'variableChanged', 'variableDeleted', 'variables', 'editorDocument', 'editorLibrary', 'editorPreview']);

// Narrow additive registration: no second event connection and no playout mutations.
import type { EditorEvent } from '../../shared/editor-api';
const editorListeners = new Set<(event: EditorEvent) => void>();
export function subscribeEditorEvents(listener: (event: EditorEvent) => void): () => void {
  editorListeners.add(listener); return () => { editorListeners.delete(listener); };
}
export function notifyEditorEvent(frame: EventFrame): void {
  if (!frame.kind.startsWith('editor') || !frame.payload || typeof frame.payload !== 'object') return;
  for (const listener of editorListeners) listener(frame as EditorEvent);
}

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
  if (typeof f.rev !== 'number' || !Number.isSafeInteger(f.rev) || f.rev < 0 ||
      typeof f.epoch !== 'string' || !/^[0-9a-f]{32}$/i.test(f.epoch) ||
      typeof f.kind !== 'string' || !KINDS.has(f.kind)) return null;
  return { epoch: f.epoch, rev: f.rev, kind: f.kind as EventFrame['kind'], payload: f.payload };
}
