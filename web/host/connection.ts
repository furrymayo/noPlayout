import type { HostDown, HostUp, Role } from './protocol';
import { parseHostMessage } from './validation';

export interface LaunchIdentity { inc: number; token: string }
const roles: Role[] = ['program', 'preview', 'web-program', 'web-fill', 'web-key', 'editor'];
/**
 * Channel and role from `?channel=…&role=…` (the program page), else from a role-page path
 * `/out/<channel>/<role>` (PLAN §2.10.2; the preview is served there from M4, ADR 0124).
 * Neither form carries authority: the engine checks `Register` (§2.14).
 */
export function pageIdentity(search: string, pathname: string): { channel: string; role: Role } {
  const q = new URLSearchParams(search);
  let role = q.get('role'); let channel = q.get('channel');
  if (!role && !channel) {
    const m = /^\/out\/([^/]+)\/([^/]+)\/?$/.exec(pathname);
    if (m) { channel = decodeURIComponent(m[1]); role = m[2]; }
  }
  if (!role || !roles.includes(role as Role) || !channel) throw new Error('Renderer requires channel and role');
  return { channel, role: role as Role };
}
interface Socket {
  readonly readyState: number;
  onopen: (() => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onclose: (() => void) | null;
  send(value: string): void; close(): void;
}
interface ConnectionOptions<M extends { type: string } = HostDown> {
  channel: string; role: Role; origin: string;
  /** WebSocket path; default is the channel host bus. The editor page uses its private session path. */
  path?: string;
  /** Message validator; default is the host protocol. The editor page adds its command envelope. */
  parse?: (json: string) => M;
  connect?: (url: string) => Socket;
  now?: () => number;
  onOpen?: () => void; onMessage?: (m: M, roundTripMs?: number) => void; onDisconnect?: () => void;
}
/** Pages the engine launches itself and credentials through noplayoutLaunch; they never retry on their own. */
const launchedRoles: Role[] = ['program', 'editor'];
/** Page transport only. A role never establishes authority; the engine checks Register. */
export class HostConnection<M extends { type: string } = HostDown, U extends { type: string } = HostUp> {
  private socket?: Socket;
  private launched = false;
  private closed = false;
  private retry?: ReturnType<typeof setTimeout>;
  constructor(private readonly options: ConnectionOptions<M>) {
    if (!launchedRoles.includes(options.role)) this.open();
  }
  launch(identity: LaunchIdentity): void {
    if (!launchedRoles.includes(this.options.role) || this.launched || this.closed) throw new Error('Launch identity already consumed or role is not launched by the engine');
    if (!Number.isSafeInteger(identity.inc) || identity.inc < 0 || !identity.token) throw new Error('Invalid launch identity');
    this.launched = true;
    this.open({ inc: identity.inc, token: identity.token });
  }
  send(message: U | HostUp): void {
    if (!this.closed && this.socket?.readyState === 1) this.socket.send(JSON.stringify(message));
  }
  close(): void {
    this.closed = true; clearTimeout(this.retry); this.socket?.close();
  }
  private open(identity?: LaunchIdentity): void {
    const options = this.options;
    const url = new URL(options.path ?? `/ws/host/${encodeURIComponent(options.channel)}`, options.origin);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    const socket = (options.connect ?? ((url) => new WebSocket(url) as unknown as Socket))(url.href);
    this.socket = socket;
    const now = options.now ?? (() => performance.now());
    const parse = options.parse ?? (parseHostMessage as unknown as (json: string) => M);
    let registeredAt: number | undefined;
    socket.onopen = () => {
      registeredAt = now();
      // The identity is not taken from location/search/hash, logged or retained after Register.
      this.send({ type: 'Register', channel: options.channel, role: options.role, hostVersion: '0.0.1', ...identity });
      identity = undefined;
      options.onOpen?.();
    };
    socket.onmessage = ({ data }) => {
      try {
        const message = parse(data);
        const roundTripMs = message.type === 'Snapshot' && registeredAt !== undefined ? Math.max(0, now() - registeredAt) : undefined;
        if (message.type === 'Snapshot') registeredAt = undefined;
        options.onMessage?.(message, roundTripMs);
      } catch { this.send({ type: 'PageError', text: 'Invalid host protocol message' }); }
    };
    socket.onclose = () => {
      options.onDisconnect?.();
      // A CEF program or editor page must be reloaded/re-launched by its supervisor, not downgrade
      // into an uncredentialled mirror. Mirrors rebuild from a fresh Snapshot on reconnect.
      if (!this.closed && !launchedRoles.includes(options.role)) this.retry = setTimeout(() => this.open(), 1000);
    };
  }
}
