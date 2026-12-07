// The monitors' and channel tabs' derivations (UI.md §2.2 "Monitors"; ADR 0133 / ADR-G):
// which channel tab is active (it follows the selected item, a click holds until the
// selection moves), the tab marks (red dot, amber ▲, ● !), the preview header and footer.
// Pure; `Monitors.svelte` and `ChannelTabs.svelte` render what these return.

import type { ChannelHealthView, ChannelPlayout, CuedEntry, Degraded, OnAirEntry, PlayoutSnapshot, Show } from '../../lib/types.ts';
import { degradedChannels } from '../../shell/lights.ts';
import { strip as W } from '../../wording/strip.ts';
import { standbyLight, tabWarns } from '../strip/recovery.ts';

/** The tab the operator clicked, remembered against the selection it was clicked under. */
export interface TabChoice {
  chosen: string | null;
  forSelected: string | null;
}

/** The selected item's target channel, from the show document. */
export function selectedChannel(doc: Show | null, selected: string | null): string | null {
  if (!doc || !selected) return null;
  return doc.items.find((i) => i.id === selected)?.target.channelId ?? null;
}

/**
 * The active channel: the operator's click holds while the selection it was made under stays;
 * otherwise the selected item's channel; otherwise the last click or the first channel.
 */
export function activeChannel(ids: string[], selected: string | null, selectedCh: string | null, tab: TabChoice): string | null {
  if (ids.length === 0) return null;
  const chosen = tab.chosen && ids.includes(tab.chosen) ? tab.chosen : null;
  if (chosen && tab.forSelected === selected) return chosen;
  if (selectedCh && ids.includes(selectedCh)) return selectedCh;
  return chosen ?? ids[0]!;
}

export interface TabModel {
  id: string;
  name: string;
  active: boolean;
  /** Red dot: graphics on air (UI.md §2.2). */
  onAir: boolean;
  /** Amber ▲: the channel's standby light is amber (§2.9). */
  warn: boolean;
  /** `● !`: a degraded step's structured channelId matches this channel (D16). */
  degraded: boolean;
}

export interface TabsInput {
  ids: string[];
  name: (id: string) => string;
  active: string | null;
  playout: PlayoutSnapshot | null;
  channels: ChannelHealthView[] | undefined;
  degraded: Degraded[];
  now: Date;
}

export function tabsFor(input: TabsInput): TabModel[] {
  const degraded = degradedChannels(input.degraded);
  return input.ids.map((id) => {
    const ch = input.playout?.channels[id];
    const health = input.channels?.find((c) => c.id === id);
    const light = standbyLight(health, { channelName: input.name(id), onAir: ch?.onAir ?? [], now: input.now });
    return {
      id,
      name: input.name(id),
      active: id === input.active,
      onAir: (ch?.onAir.length ?? 0) > 0,
      warn: tabWarns(light),
      degraded: degraded.has(id),
    };
  });
}

/** "12" + "L3 · #11 Carter" for the preview header; `null` with nothing cued. */
export function previewHeader(cued: CuedEntry | undefined): { takeId: number; name: string } | null {
  return cued ? { takeId: cued.takeId, name: cued.name } : null;
}

/** "Takes to Layer 3" or "Takes to Layer 3 · replaces 11 L3 · #23 Mitchell on air" (§2.2 Δ10). */
export function previewFooter(cued: CuedEntry | undefined, onAir: OnAirEntry[]): string | null {
  if (!cued) return null;
  const holder = onAir.find((e) => e.layer === cued.layer);
  return holder ? W.TAKES_TO_REPLACES(cued.layer, holder.label) : W.TAKES_TO(cued.layer);
}

/** The channel's on-air entries sorted by layer (the strip's order). */
export function onAirByLayer(ch: ChannelPlayout | undefined): OnAirEntry[] {
  return [...(ch?.onAir ?? [])].sort((a, b) => a.layer - b.layer);
}

/**
 * Run `start` while the page is visible and stop it while hidden (ADR-G: a hidden tile closes
 * its socket). Returns the uninstaller. `doc` is injectable for tests.
 */
export function whileVisible(start: () => () => void, doc: Document = document): () => void {
  let stop: (() => void) | null = null;
  const apply = () => {
    if (doc.hidden) {
      stop?.();
      stop = null;
    } else if (!stop) {
      stop = start();
    }
  };
  apply();
  doc.addEventListener('visibilitychange', apply);
  return () => {
    doc.removeEventListener('visibilitychange', apply);
    stop?.();
    stop = null;
  };
}
