// Program monitor client (M2-D6): one WebSocket to `/ws/monitor/<channel>/program`; each binary
// message is a JPEG, answered with text "next" once it has been drawn (one frame in flight);
// text `{"state":"no_signal"}` means no frame for 1 s. Reconnects with a short back-off. The
// socket is injectable so the state machine is unit-tested without a browser.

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
      if (this.socket === socket) this.socket = undefined;
      this.o.onDisconnected?.();
      this.scheduleRetry();
    };
  }

  private async receive(socket: MonitorSocket, data: unknown): Promise<void> {
    if (typeof data === 'string') {
      if (data.trim() === NO_SIGNAL) this.o.onNoSignal();
      return;
    }
    let bytes: ArrayBuffer;
    if (data instanceof ArrayBuffer) bytes = data;
    else if (typeof Blob !== 'undefined' && data instanceof Blob) bytes = await data.arrayBuffer();
    else return;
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
