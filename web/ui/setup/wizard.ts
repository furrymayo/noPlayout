// The Output Setup wizard's model (UI.md §1, §1.5; ADR 0134): pure functions over a settings
// document draft (format, channels, NDI per channel), the per-step validation that gates Next,
// first-launch detection, the Test step's rows and the on-air note. Components are thin.

import type { ChannelHealth, Health, RuntimeNotice, SenderHealth } from '../health.ts';
import { GLYPH, type Tone, senderLabel, senderStatus, senderTone } from '../health.ts';
import type { Channel, ChannelId, FieldError, Ndi, PlayoutSnapshot, Settings, SettingsStatus, VideoFormat } from '../lib/types.ts';
import { setup as W } from '../wording/setup.ts';
import { CHANNEL_IDS, MAX_CHANNELS, validateChannels } from '../settings/validate.ts';
import { DEFAULT_FORMAT, formatLabel } from './formats.ts';

export const STEPS = ['format', 'channels', 'outputs', 'test'] as const;

/** UI.md §1.5: unlike Health's transient startup notice, detection stays in place in the wizard. */
export function wizardRuntimeNotice(previous: RuntimeNotice, health: Health | null): RuntimeNotice {
  if (health?.ndi?.runtime.state === 'missing') return 'missing';
  if (health?.ndi?.runtime.state === 'ok' && previous !== null) return 'found';
  return null;
}
export type Step = (typeof STEPS)[number];

export function stepIndex(step: Step): number {
  return STEPS.indexOf(step);
}

export function stepLabel(step: Step): string {
  switch (step) {
    case 'format':
      return W.STEP_FORMAT;
    case 'channels':
      return W.STEP_CHANNELS;
    case 'outputs':
      return W.STEP_OUTPUTS;
    case 'test':
      return W.STEP_TEST;
  }
}

/** The stepper's label for a done step: "Format · 1080p59.94", "Channels · 2" (r4 p.12). */
export function stepResult(doc: Settings, step: Step): string | null {
  switch (step) {
    case 'format':
      return formatLabel(showFormat(doc));
    case 'channels':
      return String(doc.channels.length);
    default:
      return null;
  }
}

export const DEFAULT_LAYERS = 10;

/** The show format = channel 1's (Settings → Outputs "Format · All channels"). */
export function showFormat(doc: Settings): VideoFormat {
  return doc.channels[0]?.format ?? DEFAULT_FORMAT;
}

const clone = <T>(v: T): T => structuredClone(v);

/** Step 1 sets every channel (UI.md §1.2: all channels use the format from step 1). */
export function setShowFormat(doc: Settings, format: VideoFormat): Settings {
  const next = clone(doc);
  for (const ch of next.channels) ch.format = { ...format };
  return next;
}

export function defaultNdi(): Ndi {
  return { enabled: true, sourceName: null, mode: 'fillAlpha', fillType: null };
}

export function nextChannelId(doc: Settings): ChannelId | null {
  const used = new Set(doc.channels.map((c) => c.id));
  return CHANNEL_IDS.find((id) => !used.has(id)) ?? null;
}

/** UI.md §1.2: new channels start as "Channel {n}" with "Video Board" as placeholder text. */
export function addChannel(doc: Settings): Settings {
  if (doc.channels.length >= MAX_CHANNELS) return doc;
  const id = nextChannelId(doc);
  if (!id) return doc;
  const next = clone(doc);
  next.channels.push({
    id,
    name: W.CHANNEL_NEW_NAME(next.channels.length + 1),
    format: { ...showFormat(doc) },
    layers: DEFAULT_LAYERS,
    web: { enabled: false },
    ndi: defaultNdi(),
  });
  return next;
}

/** Channel 1 can't be removed (UI.md §1.2). */
export function canRemoveChannel(doc: Settings, id: ChannelId): boolean {
  return id !== '1' && doc.channels.some((c) => c.id === id);
}

export function removeChannel(doc: Settings, id: ChannelId): Settings {
  if (!canRemoveChannel(doc, id)) return doc;
  const next = clone(doc);
  next.channels = next.channels.filter((c) => c.id !== id);
  return next;
}

export function channelIndex(doc: Settings, id: ChannelId): number {
  return doc.channels.findIndex((c) => c.id === id);
}

export function updateChannel(doc: Settings, id: ChannelId, change: (ch: Channel) => void): Settings {
  const next = clone(doc);
  const ch = next.channels.find((c) => c.id === id);
  if (ch) change(ch);
  return next;
}

export function renameChannel(doc: Settings, id: ChannelId, name: string): Settings {
  return updateChannel(doc, id, (ch) => {
    ch.name = name;
  });
}

/**
 * Edit the source name field: the text as typed, or `null` when it is cleared or equals the
 * name it would follow anyway (D-001: follows renames until edited).
 */
export function setSourceName(doc: Settings, id: ChannelId, text: string): Settings {
  return updateChannel(doc, id, (ch) => {
    const trimmed = text.trim();
    ch.ndi.sourceName = trimmed === '' ? null : text;
  });
}

/** Switching mode applies that mode's default unless the user has picked one (UI.md §1.3). */
export function setNdiMode(doc: Settings, id: ChannelId, mode: Ndi['mode']): Settings {
  return updateChannel(doc, id, (ch) => {
    ch.ndi.mode = mode;
  });
}

export function setNdiEnabled(doc: Settings, id: ChannelId, enabled: boolean): Settings {
  return updateChannel(doc, id, (ch) => {
    ch.ndi.enabled = enabled;
  });
}

/** `null` = the mode's default (D-010 / D-045), so a default pick leaves the field at `null`. */
export function setFillType(doc: Settings, id: ChannelId, fillType: NonNullable<Ndi['fillType']>): Settings {
  return updateChannel(doc, id, (ch) => {
    ch.ndi.fillType = fillType;
  });
}

/** Outputs step: a channel with no output turned on blocks Next (UI.md §1.3 "Next"). */
export function noOutputErrors(doc: Settings): FieldError[] {
  return doc.channels.flatMap((c, i) =>
    c.ndi.enabled ? [] : [{ path: `/channels/${i}/ndi/enabled`, message: W.NO_OUTPUT(c.name.trim() || c.id) }],
  );
}

/** What blocks Next on each step; the Test step has nothing to validate. */
export function stepErrors(doc: Settings, step: Step): FieldError[] {
  const all = validateChannels(doc.channels);
  switch (step) {
    case 'format':
      return [];
    case 'channels':
      return all.filter((e) => /^\/channels(\/\d+\/name)?$/.test(e.path));
    case 'outputs':
      return [...all.filter((e) => e.path.includes('/ndi/')), ...noOutputErrors(doc)];
    case 'test':
      return [];
  }
}

export function canGoNext(doc: Settings, step: Step): boolean {
  return stepErrors(doc, step).length === 0;
}

/**
 * First launch: the store loaded its defaults because no settings file existed yet
 * (`loadedFrom: "defaults"`), outside the test harness. Shows "Skip for now" instead of Cancel.
 */
export function isFirstLaunch(status: SettingsStatus | null | undefined): boolean {
  return !!status && status.loadedFrom === 'defaults' && !status.harnessMode;
}

export function documentsDiffer(a: Settings, b: Settings): boolean {
  return JSON.stringify(a) !== JSON.stringify(b);
}

/** Names of the channels with graphics on air, for the re-run note (r3 p.7). */
export function onAirChannelNames(playout: PlayoutSnapshot | null, name: (id: ChannelId) => string): string[] {
  if (!playout) return [];
  return Object.entries(playout.channels)
    .filter(([, ch]) => ch.onAir.length > 0)
    .map(([id]) => name(id));
}

/** "Main and Video Board" (UI.md §1.5 "Main and Video Board will send when you finish"). */
export function joinNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? '';
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

export interface TestRow {
  name: string;
  tone: Tone;
  glyph: string;
  /** "NDI  NOPLAYOUT Main" */
  label: string;
  status: string;
  /** The one actionable sentence under an amber or red row (UI.md §1.4). */
  whatToDo: string | null;
}

/** An error reason about a name clash gets the r3 p.6 "Go Back" line; others show as they are. */
function whatToDoFor(s: SenderHealth): string | null {
  switch (s.state) {
    case 'waiting':
      return W.WAITING_WHAT_TO_DO;
    case 'error':
      return /\bname\b/i.test(s.detail ?? '') ? W.ERROR_NAME_WHAT_TO_DO : null;
    default:
      return null;
  }
}

/** One row per NDI sender of the channel (UI.md §1.4; rev 4: no Web rows). */
export function testRows(ch: ChannelHealth | null): TestRow[] {
  if (!ch) return [];
  return ch.ndi.senders.map((s) => {
    const tone = senderTone(s.state);
    return {
      name: s.name,
      tone,
      glyph: GLYPH[tone],
      label: senderLabel(s),
      status: senderStatus(s),
      whatToDo: whatToDoFor(s),
    };
  });
}

/** The toast after Skip for now (m4-wording §2 Wizard), for channel 1. */
export function skipToast(doc: Settings, runtimeMissing: boolean): string {
  const main = doc.channels[0];
  const name = main?.name ?? W.CHANNEL_DEFAULT_NAME;
  const source = main ? `NOPLAYOUT ${main.name.trim()}` : `NOPLAYOUT ${W.CHANNEL_DEFAULT_NAME}`;
  const effective = main?.ndi.sourceName?.trim() || source;
  return runtimeMissing ? W.SKIP_TOAST_NO_RUNTIME(name, effective) : W.SKIP_TOAST(name, effective);
}
