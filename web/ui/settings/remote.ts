// Settings → Remote control (UI.md §4; r3 p.16; m4-wording §2): the API address, the Fire by
// Take ID table, the port-in-use state from Health's listener block, the RossTalk status line,
// the access token state and the Try it result. Pure; the component renders these.

import { ROUTES, fillPath } from '../lib/routes.ts';
import type { ListenerStatus, RossTalkHealth, RundownItem, Scope, Server } from '../lib/types.ts';
import { settings as W } from '../wording/settings.ts';

export const EXAMPLE_TAKE_ID = 12;

/** "http://192.0.2.10:8686/api": the first LAN address (GAP-A2), else loopback. */
export function apiAddress(lan: readonly string[], port: number): string {
  const host = lan[0] ?? '127.0.0.1';
  return `http://${host}:${port}/api`;
}

export function apiDocsUrl(origin: string): string {
  return `${origin}/api/docs`;
}

export interface FireRow {
  does: string;
  /** "POST /api/v1/takeid/12/cue" */
  request: string;
  /** The full URL(s) copied into a Companion button. */
  copy: string;
}

/** The table as drawn (r3 p.16), from the routes table so a path change moves it. */
export function fireRows(base: string, n: number = EXAMPLE_TAKE_ID): FireRow[] {
  const origin = base.replace(/\/api$/, '');
  const line = (key: keyof typeof ROUTES) => {
    const route = ROUTES[key];
    const path = fillPath(route.path, { n });
    return { request: `${route.method} ${path}`, copy: `${route.method} ${origin}${path}` };
  };
  const cued = (['rundownTake', 'rundownNextStep', 'rundownOut'] as const).map(line);
  return [
    { does: W.FIRE_CUE(n), ...line('takeidCue') },
    { does: W.FIRE_TAKE(n), ...line('takeidTake') },
    { does: W.FIRE_NEXT(n), ...line('takeidNextStep') },
    { does: W.FIRE_OUT(n), ...line('takeidOut') },
    {
      does: W.FIRE_CUED,
      request: cued.map((c, i) => (i === 0 ? c.request : c.request.replace(/^POST \/api\/v1\/rundown/, ''))).join(' · '),
      copy: cued.map((c) => c.copy).join('\n'),
    },
  ];
}

export interface PortInUse {
  port: number;
  reason: string;
  suggested: number;
}

/** The listener failed to bind (UI.md §4 "Port in use"): the reason and the port to offer. */
export function portInUse(listener: ListenerStatus | null | undefined): PortInUse | null {
  if (!listener || typeof listener === 'string' || !('failed' in listener)) return null;
  const f = listener.failed;
  return { port: f.port, reason: f.reason, suggested: f.suggestedPort ?? Math.min(f.port + 1, 65535) };
}

export function scopeLabel(scope: Scope): string {
  switch (scope) {
    case 'anyone':
      return W.SCOPE_ANYONE;
    case 'lan':
      return W.SCOPE_LAN;
    case 'localhost':
      return W.SCOPE_LOCALHOST;
  }
}

export const SCOPES: readonly Scope[] = ['anyone', 'lan', 'localhost'];

/** A token is set (a string from loopback, `{set: true}` from a LAN read). */
export function tokenIsSet(token: Server['accessToken']): boolean {
  if (typeof token === 'string') return token.length > 0;
  return !!token && token.set;
}

export function tokenStateLine(token: Server['accessToken']): string {
  return tokenIsSet(token) ? W.TOKEN_SET : W.TOKEN_NONE;
}

const ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';

/** A 32-character token of letters and digits (the rule: 16–128 of `[A-Za-z0-9_-]`). */
export function generateToken(random: (bytes: Uint8Array<ArrayBuffer>) => Uint8Array = (b) => crypto.getRandomValues(b)): string {
  const bytes = random(new Uint8Array(new ArrayBuffer(32)));
  let out = '';
  for (const b of bytes) out += ALPHABET[b % ALPHABET.length];
  return out;
}

export interface RossTalkLine {
  text: string;
  tone: 'ok' | 'off' | 'error';
  /** The port to offer when the listener's port is taken. */
  suggested: number | null;
}

/** m4-wording §2 RossTalk status line; `null` until Health has the block (R's health). */
export function rossTalkLine(h: RossTalkHealth | undefined): RossTalkLine | null {
  if (!h) return null;
  switch (h.state) {
    case 'listening':
      return { text: W.ROSSTALK_LISTENING(h.port, h.tcpClients), tone: 'ok', suggested: null };
    case 'failed':
      return { text: W.ROSSTALK_FAILED(h.reason ?? ''), tone: 'error', suggested: Math.min(h.port + 1, 65535) };
    default:
      return { text: W.ROSSTALK_OFF, tone: 'off', suggested: null };
  }
}

/** A typed Take ID: 1–9999 or `null`. */
export function parseTakeId(text: string): number | null {
  if (!/^\d{1,4}$/.test(text.trim())) return null;
  const n = Number(text.trim());
  return n >= 1 && n <= 9999 ? n : null;
}

/** "12 L3 · #11 Player Name → Main · Layer 3" (m4-wording §2 Try it). */
export function tryResult(item: RundownItem, channelName: string): string {
  return W.TRY_FOUND(`${item.takeId} ${item.name}`, channelName, item.target.layer);
}
