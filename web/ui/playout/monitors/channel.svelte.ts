// The active channel tab (UI.md §2.2: tabs follow the selected item; a click holds until the
// selection moves). One `$state` so the monitors, the strip and anyone else read the same
// channel; the rule itself is `activeChannel()` in `monitors.ts`.

import { type Store, channelIds, store } from '../../lib/store.svelte.ts';
import { type TabChoice, activeChannel, selectedChannel } from './monitors.ts';

export const tab: TabChoice = $state({ chosen: null, forSelected: null });

/** The channel the monitors and the strip show; `null` before any channel is known. */
export function currentChannel(s: Store = store): string | null {
  const selected = s.playout?.selected ?? null;
  return activeChannel(channelIds(s), selected, selectedChannel(s.document, selected), tab);
}

/** A click on a tab. */
export function chooseChannel(id: string, s: Store = store): void {
  tab.chosen = id;
  tab.forSelected = s.playout?.selected ?? null;
}

export function resetTab(): void {
  tab.chosen = null;
  tab.forSelected = null;
}
