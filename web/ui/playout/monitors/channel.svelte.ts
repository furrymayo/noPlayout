// One active-channel state for the U1 grid and U2 monitors/strip (UI.md §2.2).
import { type Store, channelIds, store } from '../../lib/store.svelte.ts';
import { showChannel, view } from '../view.svelte.ts';
import { activeChannel, selectedChannel } from './monitors.ts';

/** Pure derivation also works in a mounted panel without the enclosing grid. */
export function currentChannel(s: Store = store): string | null {
  const selected = s.playout?.selected ?? null;
  return activeChannel(channelIds(s), selected, selectedChannel(s.document, selected), {
    chosen: view.channelPinned ? view.channel : null,
    forSelected: view.forSelected,
  });
}

export function chooseChannel(id: string, s: Store = store): void {
  showChannel(id, s.playout?.selected ?? null);
}

export function resetTab(): void {
  view.channel = null;
  view.channelPinned = false;
  view.forSelected = null;
}
