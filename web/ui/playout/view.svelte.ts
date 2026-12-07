// Playout's shared view state (U1): the channel tab on screen (follows the selected item,
// UI.md §2.2 Δ8; U2's ChannelTabs sets it on a click), the on-air arrival order this window
// observed (for "most recently taken", §2.3), the last instance this window took, and the
// hooks U2 can register for keys the transport does not own (Ctrl+Enter send pending).

import type { ChannelId, ChannelPlayout, ItemId } from '../lib/types.ts';
import { store } from '../lib/store.svelte.ts';
import { shellActions } from '../lib/actions.svelte.ts';

export interface PlayoutView {
  /** The channel whose monitors / strip are shown; `null` until the store has channels. */
  channel: ChannelId | null;
  /** Set by a tab click; cleared when the selection moves (tabs follow the selected item). */
  channelPinned: boolean;
  /** The selection at the tab click; a different selection releases that pin. */
  forSelected: ItemId | null;
  /** The instance this window took last, if any. */
  lastTaken: { channel: ChannelId; instanceId: string } | null;
}

export const view: PlayoutView = $state({ channel: null, channelPinned: false, forSelected: null, lastTaken: null });

/** Compatibility name for the single shell action registry used by U2. */
export const keyHooks = shellActions;

/** Tests: back to the start. */
export function resetView(): void {
  view.channel = null;
  view.channelPinned = false;
  view.forSelected = null;
  view.lastTaken = null;
  arrivals.clear();
  counter = 0;
}

const arrivals = new Map<string, number>();
let counter = 0;

/** Stamp every on-air instance seen for the first time; higher stamps are newer. */
export function noteArrivals(channels: Record<ChannelId, ChannelPlayout>): void {
  const live = new Set<string>();
  for (const c of Object.values(channels)) {
    for (const e of c.onAir) {
      live.add(e.instanceId);
      if (!arrivals.has(e.instanceId)) arrivals.set(e.instanceId, ++counter);
    }
  }
  for (const id of arrivals.keys()) {
    if (!live.has(id)) arrivals.delete(id);
  }
}

export function arrivalOf(instanceId: string): number {
  return arrivals.get(instanceId) ?? 0;
}

/** A tab click: show that channel until the selection moves. */
export function showChannel(channel: ChannelId, selected: ItemId | null = store.playout?.selected ?? null): void {
  view.channel = channel;
  view.channelPinned = true;
  view.forSelected = selected;
}

/** The selection moved: the tabs follow it. */
export function followSelection(channel: ChannelId | null): void {
  view.channelPinned = false;
  if (channel) view.channel = channel;
}
