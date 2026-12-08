// Playout view state: channel choice and the shared key action registry.
// On-air ordering belongs to the engine's takeSeq, never this window's arrival history.

import type { ChannelId, ItemId } from '../lib/types.ts';
import { store } from '../lib/store.svelte.ts';
import { shellActions } from '../lib/actions.svelte.ts';

export interface PlayoutView {
  /** The channel whose monitors / strip are shown; `null` until the store has channels. */
  channel: ChannelId | null;
  /** Set by a tab click; cleared when the selection moves (tabs follow the selected item). */
  channelPinned: boolean;
  /** The selection at the tab click; a different selection releases that pin. */
  forSelected: ItemId | null;
}

export const view: PlayoutView = $state({ channel: null, channelPinned: false, forSelected: null });

/** Compatibility name for the single shell action registry used by U2. */
export const keyHooks = shellActions;

/** Tests: back to the start. */
export function resetView(): void {
  view.channel = null;
  view.channelPinned = false;
  view.forSelected = null;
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
