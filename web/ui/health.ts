// The engine's health document (noplayout-core health.rs, outputs.rs) and the words the app
// shows for it: the M0 status line, and the M2 Health channel block (UI.md rev 4 §6, §0.5,
// §1.5). Everything on screen is built here so it can be unit-tested without a DOM.

export type ChildState = 'starting' | 'ok' | 'missing' | 'failed' | 'exited';

export interface ChildHealth {
  state: ChildState;
  pid: number | null;
  version: string | null;
  cef_version: string | null;
  chromium_version: string | null;
  paints: number | null;
  detail: string | null;
}

export type RuntimeState = 'ok' | 'missing' | 'unknown';

/** `ndi.runtime` (M2-D5): the latest NDI runtime detection from the output process. */
export interface RuntimeHealth {
  state: RuntimeState;
  version: string | null;
  searched: string[];
  detail: string | null;
  install_url: string | null;
}

export type SenderKind = 'fill_alpha' | 'fill' | 'key';
export type SenderState = 'sending' | 'waiting' | 'slow' | 'error' | 'off';

export interface SenderHealth {
  name: string;
  kind: SenderKind;
  state: SenderState;
  receivers: number;
  detail: string | null;
}

export interface ChannelHealth {
  id: string;
  name: string;
  format: { width: number; height: number; rate_num: number; rate_den: number; label: string };
  frames: {
    rate_fps: number;
    nominal_fps: number;
    dropped: number;
    duplicated: number;
    last_drop_utc_ms: number | null;
    submit_blocked: number;
    pair_partial: number;
  };
  ndi: {
    enabled: boolean;
    layout: 'fill_alpha' | 'fill_key' | null;
    fill_type: 'shaped' | 'unshaped' | null;
    senders: SenderHealth[];
  };
  test_pattern: boolean;
}

export interface Health {
  engine: { state: string; version: string; pid: number; uptime_ms: number };
  renderer: ChildHealth;
  output: ChildHealth;
  ndi?: { runtime: RuntimeHealth };
  channels?: ChannelHealth[];
}

/** What the app shell reports (noplayout-app `engine_status`). */
export interface EngineStatus {
  /** `spawned`: this app started the engine; `attached`: it was already running. */
  mode: 'spawned' | 'attached' | 'none';
  port: number;
  health: Health | null;
  error: string | null;
  /** Launch token for the engine's loopback UI routes; absent when attached (M2). */
  token?: string | null;
}

const childWords: Record<ChildState, string> = {
  starting: 'starting',
  ok: 'OK',
  missing: 'not found',
  failed: 'failed',
  exited: 'stopped',
};

/** "Renderer: CEF 156.0.31 OK", "Renderer: starting", "Renderer: failed". */
export function rendererLine(r: ChildHealth): string {
  const word = childWords[r.state];
  if (r.state === 'ok' && r.cef_version) {
    return `Renderer: CEF ${r.cef_version} ${word}`;
  }
  return `Renderer: ${word}`;
}

/** The M0 status line: "Engine: running · Renderer: CEF 156.0.31 OK". */
export function statusLine(s: EngineStatus): string {
  if (!s.health) {
    return s.mode === 'none' ? 'Engine: not running' : 'Engine: starting';
  }
  return `Engine: ${s.health.engine.state} · ${rendererLine(s.health.renderer)}`;
}

// ---- M2 Health channel block (UI.md §6) ----------------------------------------------------

/** Output light colour (UI.md §0.3): green sending, amber waiting, red error, grey off. */
export type Light = 'green' | 'amber' | 'red' | 'grey';

export function senderLight(s: SenderState): Light {
  switch (s) {
    case 'sending':
      return 'green';
    case 'waiting':
    case 'slow':
      return 'amber';
    case 'error':
      return 'red';
    case 'off':
      return 'grey';
  }
}

/** The "Status" cell of an output row (UI.md §6, §1.4). */
export function senderStatus(s: SenderHealth): string {
  switch (s.state) {
    case 'sending':
      return 'Sending';
    case 'waiting':
      return 'Waiting for a receiver';
    case 'slow':
      return 'Slow';
    case 'error':
      return s.detail ? `Error: ${s.detail}` : 'Error';
    case 'off':
      return 'Off';
  }
}

/** The "Output" cell: "NDI  NOPLAYOUT Main" (the ® is carried by the block's link line). */
export function senderLabel(s: SenderHealth): string {
  return `NDI  ${s.name}`;
}

const rank: Record<Light, number> = { grey: 0, green: 1, amber: 2, red: 3 };

/** Worst output wins (UI.md §0.2). */
export function channelLight(ch: ChannelHealth): Light {
  let worst: Light = 'grey';
  for (const s of ch.ndi.senders) {
    const l = senderLight(s.state);
    if (rank[l] > rank[worst]) worst = l;
  }
  return worst;
}

const plural = (n: number, one: string, many: string) => (n === 1 ? one : many);

/**
 * The per-channel summary line (UI.md §6: "All outputs sending", "1 output has an error").
 * Waiting and off wording follow §1.4 and §0.3; see the ambiguity list for Usopp.
 */
export function channelSummary(ch: ChannelHealth): { light: Light; text: string } {
  const senders = ch.ndi.senders;
  if (senders.length === 0) {
    return { light: 'grey', text: 'No outputs' };
  }
  const errors = senders.filter((s) => s.state === 'error').length;
  if (errors > 0) {
    return { light: 'red', text: `${errors} ${plural(errors, 'output has', 'outputs have')} an error` };
  }
  const waiting = senders.filter((s) => s.state === 'waiting' || s.state === 'slow').length;
  if (waiting > 0) {
    return {
      light: 'amber',
      text: `${waiting} ${plural(waiting, 'output', 'outputs')} waiting for a receiver`,
    };
  }
  if (senders.every((s) => s.state === 'sending')) {
    return { light: 'green', text: 'All outputs sending' };
  }
  return { light: 'grey', text: 'Outputs starting' };
}

/** "Main · 1080p59.94" */
export function channelTitle(ch: ChannelHealth): string {
  return `${ch.name} · ${ch.format.label}`;
}

/** 24 h clock with seconds (UI.md §0.2), local time. */
export function clockTime(utcMs: number): string {
  const d = new Date(utcMs);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
}

/** "59.94" / "60" / "0" */
export function fps(v: number): string {
  if (!Number.isFinite(v)) return '0';
  return Number.isInteger(v) ? String(v) : v.toFixed(2).replace(/\.?0+$/, '');
}

/**
 * "Frame rate 59.94 / 59.94 · Dropped 0 · Duplicated 2 (last: 14:12:40)"
 * The "(last: …)" is the time of the last drop and appears only once a drop was seen.
 */
export function framesLine(ch: ChannelHealth, formatTime: (utcMs: number) => string = clockTime): string {
  const f = ch.frames;
  let line = `Frame rate ${fps(f.rate_fps)} / ${fps(f.nominal_fps)} · Dropped ${f.dropped} · Duplicated ${f.duplicated}`;
  if (f.last_drop_utc_ms !== null && f.last_drop_utc_ms !== undefined) {
    line += ` (last: ${formatTime(f.last_drop_utc_ms)})`;
  }
  return line;
}

/** Non-zero dropped turns amber (UI.md §6). */
export function droppedIsAmber(ch: ChannelHealth): boolean {
  return ch.frames.dropped > 0;
}

/** The NDI runtime is known to be missing (UI.md §1.5 red box, §2.5). */
export function runtimeMissing(h: Health | null | undefined): RuntimeHealth | null {
  const r = h?.ndi?.runtime;
  return r && r.state === 'missing' ? r : null;
}

/** NDI's own per-OS download page (D-010), from the engine; `ndi.video` if it gave none. */
export function installUrl(r: RuntimeHealth | null): string {
  return r?.install_url || 'https://ndi.video';
}

export const NDI_SITE = 'https://ndi.video';

/** UI.md §1.5, verbatim. */
export const RUNTIME_MISSING_TEXT =
  "The NDI® Runtime isn't installed, so your channels have no output yet. Graphics still play in noPlayout; nothing leaves this computer until it's installed. noPlayout doesn't include it.";
export const GET_RUNTIME_BUTTON = 'Get NDI Runtime from ndi.video ↗';
export const CHECK_AGAIN_BUTTON = 'Check again';

/** UI.md §0.5 About wording, verbatim. */
export const ABOUT_NDI = 'NDI® is a registered trademark of Vizrt NDI AB';

/** UI.md §6 link line under a channel with NDI outputs. */
export const NDI_OUTPUTS_LINK = 'NDI® outputs';

/** UI.md §2.2: "PROGRAM · Main · renderer output". */
export function programHeader(channelName: string): string {
  return `PROGRAM · ${channelName} · renderer output`;
}

/** The channels to show; an engine before M2 health has none. */
export function channels(h: Health | null | undefined): ChannelHealth[] {
  return h?.channels ?? [];
}
