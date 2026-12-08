// The engine's health document (noplayout-core health.rs, outputs.rs) and the words the app
// shows for it: the M0 status line, and the M2 Health channel block (UI.md rev 4.1 §6, §0.5,
// §1.5). Everything on screen is built here so it can be unit-tested without a DOM.
import { healthWording } from './wording/health.ts';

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
  engine: { state: string; version: string; pid: number; uptime_ms: number; previewMonitorsEffective?: boolean; previewMonitorsAutomatic?: boolean };
  renderer: ChildHealth;
  output: ChildHealth;
  ndi?: { runtime: RuntimeHealth };
  channels?: ChannelHealth[];
}

/** What the app shell reports (noplayout-app `engine_status`). */
export interface EngineStatus {
  /** `starting`: startup has not published ownership; `attached`: it was already running. */
  mode: 'starting' | 'spawned' | 'attached' | 'none';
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
  if (s.mode === 'starting') return healthWording.ENGINE_STARTING;
  if (!s.health) {
    return s.mode === 'none' ? 'Engine: not running' : 'Engine: starting';
  }
  return `Engine: ${s.health.engine.state} · ${rendererLine(s.health.renderer)}`;
}

// ---- M2 Health channel block (UI.md rev 4.1 §6) ----------------------------------------------

/**
 * State tone, named after the locked tokens (`visual/design-tokens.md`): `ok` ● neutral (never
 * green), `warn` ▲, `error` ● with "!", `off` ○ hollow ring.
 */
export type Tone = 'ok' | 'warn' | 'error' | 'off';

/** The glyph each tone carries (design tokens "State" table). */
export const GLYPH: Record<Tone, string> = { ok: '●', warn: '▲', error: '!', off: '○' };

export function senderTone(s: SenderState): Tone {
  switch (s) {
    case 'sending':
      return 'ok';
    case 'waiting':
    case 'slow':
      return 'warn';
    case 'error':
      return 'error';
    case 'off':
      return 'off';
  }
}

/**
 * The "Status" cell of an output row (UI.md rev 4.1 §6). The engine's `off` is "configured,
 * not yet reporting" (ADR 0090 §3), so it reads "Starting…". A turned-off output ("Off",
 * receivers "—") needs the settings store: TODO(M4), see STATUS.md.
 */
export function senderStatus(s: SenderHealth): string {
  switch (s.state) {
    case 'sending':
      return 'Sending';
    case 'waiting':
      return 'Waiting for a receiver';
    case 'slow':
      return 'Sending · late frames';
    case 'error':
      return s.detail ? `Not sending: ${s.detail}` : 'Not sending';
    case 'off':
      return 'Starting…';
  }
}

/**
 * Hover on "Sending · late frames" (UI.md §6). The output process puts "A frame took ⟨n⟩ ms to
 * send at @⟨utc_ms⟩" in `detail` (ADR 0101): the time is Unix milliseconds, formatted here as
 * the local 24 h clock like the Dropped segment; the rest of the sentence is fixed.
 */
export const LATE_FRAMES_HOVER_TAIL =
  "(limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's link.";

const UTC_MS_MARKER = /@(\d+)$/;

export function senderHover(s: SenderHealth, formatTime: (utcMs: number) => string = clockTime): string | null {
  if (s.state !== 'slow' || !s.detail) return null;
  const detail = s.detail.replace(UTC_MS_MARKER, (_, ms: string) => formatTime(Number(ms)));
  return `${detail} ${LATE_FRAMES_HOVER_TAIL}`;
}

/** The "Output" cell: "NDI  NOPLAYOUT Main" (the ® is carried by the block's link line). */
export function senderLabel(s: SenderHealth): string {
  return `NDI  ${s.name}`;
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export interface Summary {
  tone: Tone;
  glyph: string;
  text: string;
}

/**
 * The per-channel summary line + light (UI.md rev 4.1 §6), worst wins in this order:
 * error → late frames → waiting → starting → all sending. Every output off: "No outputs
 * turned on". Counts are numerals with singular/plural agreement.
 */
export function channelSummary(ch: ChannelHealth): Summary {
  const senders = ch.ndi.senders;
  if (!ch.ndi.enabled || senders.length === 0) {
    return { tone: 'off', glyph: GLYPH.off, text: 'No outputs turned on' };
  }
  const count = (state: SenderState) => senders.filter((s) => s.state === state).length;
  const errors = count('error');
  if (errors > 0) {
    return { tone: 'error', glyph: GLYPH.error, text: `${plural(errors, 'output has', 'outputs have')} an error` };
  }
  const slow = count('slow');
  if (slow > 0) {
    return { tone: 'warn', glyph: GLYPH.warn, text: `${plural(slow, 'output', 'outputs')} sending late frames` };
  }
  const waiting = count('waiting');
  if (waiting > 0) {
    return {
      tone: 'warn',
      glyph: GLYPH.warn,
      text: `${plural(waiting, 'output waiting for a receiver', 'outputs waiting for receivers')}`,
    };
  }
  if (count('off') > 0) {
    return { tone: 'off', glyph: GLYPH.off, text: 'Outputs starting…' };
  }
  return { tone: 'ok', glyph: GLYPH.ok, text: 'All outputs sending' };
}

/** The channel's light is the summary's tone (worst output wins, UI.md §0.2). */
export function channelTone(ch: ChannelHealth): Tone {
  return channelSummary(ch).tone;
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

export interface FramesSegment {
  text: string;
  /** Non-zero dropped turns amber; the amber covers the whole Dropped segment (UI.md rev 4.1 §6). */
  amber: boolean;
}

/**
 * "Frame rate 59.94 / 59.94" · "Dropped 3 (last 14:12:40)" · "Duplicated 2"
 * The time sits right after Dropped and appears only once a drop has happened; Duplicated has
 * no time.
 */
export function framesSegments(
  ch: ChannelHealth,
  formatTime: (utcMs: number) => string = clockTime,
): FramesSegment[] {
  const f = ch.frames;
  let dropped = `Dropped ${f.dropped}`;
  if (f.dropped > 0 && f.last_drop_utc_ms !== null && f.last_drop_utc_ms !== undefined) {
    dropped += ` (last ${formatTime(f.last_drop_utc_ms)})`;
  }
  return [
    { text: `Frame rate ${fps(f.rate_fps)} / ${fps(f.nominal_fps)}`, amber: false },
    { text: dropped, amber: f.dropped > 0 },
    { text: `Duplicated ${f.duplicated}`, amber: false },
  ];
}

/** The frames line as one string: "Frame rate 59.94 / 59.94 · Dropped 3 (last 14:12:40) · Duplicated 2". */
export function framesLine(ch: ChannelHealth, formatTime: (utcMs: number) => string = clockTime): string {
  return framesSegments(ch, formatTime)
    .map((s) => s.text)
    .join(' · ');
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

/** UI.md rev 4.1 §6: replaces the red box in place once Check again finds the runtime. */
export const RUNTIME_FOUND_TEXT = 'NDI® Runtime found. Outputs are starting.';

/**
 * What the one runtime box at the top of Health shows (UI.md rev 4.1 §6): the §1.5 red box
 * while the runtime is missing; after it is found, the neutral "Runtime found" line until no
 * NDI output is still "Starting…"; otherwise nothing. `prev` is the last returned value, so
 * the line appears only on the missing → found transition and is not re-armed by a reload.
 */
export type RuntimeNotice = 'missing' | 'found' | null;

export function runtimeNotice(prev: RuntimeNotice, h: Health | null | undefined): RuntimeNotice {
  if (runtimeMissing(h)) return 'missing';
  const found = h?.ndi?.runtime.state === 'ok';
  if (!found) return null;
  if (prev === 'missing' || prev === 'found') {
    const starting = channels(h).some((ch) => ch.ndi.senders.some((s) => s.state === 'off'));
    return starting ? 'found' : null;
  }
  return null;
}

/** UI.md §0.5 About wording, verbatim. */
export const ABOUT_NDI = 'NDI® is a registered trademark of Vizrt NDI AB';

/** UI.md §6 link line under a channel with NDI outputs. */
export const NDI_OUTPUTS_LINK = 'NDI® outputs';

// ---- Program monitor words (UI.md rev 4.1 §2.2) ----------------------------------------------

/** UI.md §2.2: "PROGRAM · Main · renderer output". */
export function programHeader(channelName: string): string {
  return `PROGRAM · ${channelName} · renderer output`;
}

/** The channels to show; an engine before M2 health has none. */
export function channels(h: Health | null | undefined): ChannelHealth[] {
  return h?.channels ?? [];
}

/** "Connecting to Main's renderer…": the first 3 s with no frame after start or reconnect. */
export function monitorConnecting(channelName: string): string {
  return `Connecting to ${channelName}'s renderer…`;
}

/** "No picture from Main's renderer": no frame after those 3 s. Never "No signal". */
export function monitorNoPicture(channelName: string): string {
  return `No picture from ${channelName}'s renderer`;
}

/** The small line under "No picture …". */
export function monitorNoPictureNote(channelName: string): string {
  return `This is the monitor only. Health shows whether ${channelName}'s outputs are sending.`;
}

export const MONITOR_HEALTH_BUTTON = 'Health';

/** How long the monitor says "Connecting…" before "No picture" (UI.md rev 4.1 §2.2). */
export const MONITOR_CONNECTING_MS = 3000;
