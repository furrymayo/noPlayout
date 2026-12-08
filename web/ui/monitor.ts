// Monitor client (M2-D6, ADR 0133 / ADR-G): one WebSocket to `/ws/monitor/<channel>/<source>`;
// each binary message is a JPEG, answered with text "next" once it has been drawn (one frame in
// flight); text `{"state":"no_signal"}` means no frame for 1 s (program). The preview source
// also sends `{"state":"restarting"|"ok"|"unavailable"}` (ADR 0124 §3), reported through
// `onState`. Reconnects with a short back-off. The socket is injectable so the state machine
// is unit-tested without a browser.

/** The preview source's state frames (ADR 0124 §3). */
export type PreviewState = 'restarting' | 'ok' | 'unavailable';

export const PREVIEW_STATES: ReadonlySet<string> = new Set<PreviewState>(['restarting', 'ok', 'unavailable']);

/** `{"state":"restarting"}` → `restarting`; anything else (incl. `no_signal`) → `null`. */
export function parseStateFrame(text: string): PreviewState | null {
  try {
    const v = JSON.parse(text) as { state?: unknown };
    return typeof v?.state === 'string' && PREVIEW_STATES.has(v.state) ? (v.state as PreviewState) : null;
  } catch {
    return null;
  }
}

export interface MonitorSocket {
  binaryType: string;
  onopen: (() => void) | null;
  onmessage: ((event: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
  onerror: (() => void) | null;
  send(value: string): void;
  close(): void;
}

export interface MonitorOptions {
  /** `ws://127.0.0.1:8686` */
  origin: string;
  channel: string;
  source?: 'program' | 'preview';
  token: string | null;
  /** Draw one JPEG; "next" is sent when the returned promise settles. */
  onFrame: (jpeg: ArrayBuffer) => Promise<void> | void;
  onNoSignal: () => void;
  /** Preview only: the source's `restarting` / `ok` / `unavailable` text frames. */
  onState?: (state: PreviewState, reason?: 'off') => void;
  onConnected?: () => void;
  onDisconnected?: () => void;
  connect?: (url: string) => MonitorSocket;
  retryMs?: number;
  setTimer?: (f: () => void, ms: number) => unknown;
  clearTimer?: (t: unknown) => void;
}

export const NEXT = 'next';
export const NO_SIGNAL = '{"state":"no_signal"}';

export function monitorUrl(o: Pick<MonitorOptions, 'origin' | 'channel' | 'source' | 'token'>): string {
  const url = new URL(`/ws/monitor/${encodeURIComponent(o.channel)}/${o.source ?? 'program'}`, o.origin);
  url.protocol = url.protocol === 'https:' || url.protocol === 'wss:' ? 'wss:' : 'ws:';
  if (o.token) url.searchParams.set('token', o.token);
  return url.href;
}

export class MonitorClient {
  private socket?: MonitorSocket;
  private closed = false;
  private retry?: unknown;
  frames = 0;
  drawErrors = 0;

  constructor(private readonly o: MonitorOptions) {
    this.open();
  }

  close(): void {
    this.closed = true;
    (this.o.clearTimer ?? clearTimeout)(this.retry as ReturnType<typeof setTimeout>);
    this.socket?.close();
    this.socket = undefined;
  }

  private open(): void {
    if (this.closed) return;
    const connect =
      this.o.connect ?? ((url: string) => new WebSocket(url) as unknown as MonitorSocket);
    let socket: MonitorSocket;
    try {
      socket = connect(monitorUrl(this.o));
    } catch {
      this.scheduleRetry();
      return;
    }
    socket.binaryType = 'arraybuffer';
    this.socket = socket;
    socket.onopen = () => this.o.onConnected?.();
    socket.onmessage = ({ data }) => void this.receive(socket, data);
    socket.onerror = () => {};
    socket.onclose = () => {
      if (this.closed || this.socket !== socket) return;
      this.socket = undefined;
      this.o.onDisconnected?.();
      this.scheduleRetry();
    };
  }

  private async receive(socket: MonitorSocket, data: unknown): Promise<void> {
    if (this.closed || this.socket !== socket) return;
    if (typeof data === 'string') {
      if (data.trim() === NO_SIGNAL) {
        this.o.onNoSignal();
        return;
      }
      const state = parseStateFrame(data);
      if (state) {
        const reason = state === 'unavailable' && (JSON.parse(data) as { reason?: unknown }).reason === 'off' ? 'off' : undefined;
        this.o.onState?.(state, reason);
      }
      return;
    }
    let bytes: ArrayBuffer;
    if (data instanceof ArrayBuffer) bytes = data;
    else if (typeof Blob !== 'undefined' && data instanceof Blob) bytes = await data.arrayBuffer();
    else return;
    if (this.closed || this.socket !== socket) return;
    this.frames++;
    try {
      await this.o.onFrame(bytes);
    } catch {
      // A frame that cannot be decoded is dropped; the next one replaces it.
      this.drawErrors++;
    } finally {
      // One frame in flight: ask for the next only once this one is on screen.
      if (!this.closed && this.socket === socket) socket.send(NEXT);
    }
  }

  private scheduleRetry(): void {
    if (this.closed) return;
    const set = this.o.setTimer ?? setTimeout;
    this.retry = set(() => this.open(), this.o.retryMs ?? 1000);
  }
}

// ---- What the tile shows when no frame is on screen (UI.md rev 4.1 §2.2) --------------------

/**
 * `connecting`: no frame yet, within 3 s of start or of losing the picture;
 * `no-picture`: no frame after those 3 s, or the relay said `no_signal`;
 * `picture`: a frame is on screen (checkerboard behind it).
 */
export type Picture = 'connecting' | 'no-picture' | 'picture';

export interface PictureOptions {
  onChange: (state: Picture) => void;
  connectingMs?: number;
  setTimer?: (f: () => void, ms: number) => unknown;
  clearTimer?: (t: unknown) => void;
}

/** Drives the tile's words from the client's callbacks; timers are injectable for tests. */
export class PictureState {
  state: Picture = 'connecting';
  private timer?: unknown;

  constructor(private readonly o: PictureOptions) {
    this.arm();
  }

  /** A frame was drawn. */
  frame(): void {
    this.disarm();
    this.set('picture');
  }

  /** The relay reported `no_signal`: frames stopped arriving. */
  noSignal(): void {
    this.disarm();
    this.set('no-picture');
  }

  /** The socket closed; a reconnect follows. Only a lost picture restarts the 3 s window. */
  disconnected(): void {
    if (this.state === 'picture') {
      this.set('connecting');
      this.arm();
    }
  }

  close(): void {
    this.disarm();
  }

  private arm(): void {
    const set = this.o.setTimer ?? setTimeout;
    this.timer = set(() => {
      this.timer = undefined;
      if (this.state === 'connecting') this.set('no-picture');
    }, this.o.connectingMs ?? 3000);
  }

  private disarm(): void {
    if (this.timer === undefined) return;
    (this.o.clearTimer ?? clearTimeout)(this.timer as ReturnType<typeof setTimeout>);
    this.timer = undefined;
  }

  private set(next: Picture): void {
    if (this.state === next) return;
    this.state = next;
    this.o.onChange(next);
  }
}
