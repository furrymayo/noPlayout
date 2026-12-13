<script lang="ts">
  // The monitors region (UI.md §2.1 Δ8, §2.2; ADR 0133): channel tabs (only with > 1 channel)
  // over the Preview and Program tiles of the active channel. Reads the store; Playout.svelte
  // (U1) renders it into its `monitors` slot. Sockets are keyed by channel and token so a tab
  // change reconnects both tiles (ADR-G: two sockets at most).
  import { wsOrigin } from '../../lib/routes.ts';
  import { channelIds, channelName, store } from '../../lib/store.svelte.ts';
  import { navigate } from '../../shell/router.ts';
  import { programOverlay } from '../strip/recovery.ts';
  import ChannelTabs from './ChannelTabs.svelte';
  import { chooseChannel, currentChannel } from './channel.svelte.ts';
  import { onAirByLayer, tabsFor } from './monitors.ts';
  import PreviewMonitor from './PreviewMonitor.svelte';
  import ProgramMonitor from './ProgramMonitor.svelte';

  let { now = () => new Date() }: { now?: () => Date } = $props();

  const channel = $derived(currentChannel(store));
  const origin = $derived(store.engine.origin ? wsOrigin(store.engine.origin) : null);
  const tabs = $derived(
    tabsFor({
      ids: channelIds(store),
      name: (id) => channelName(id, store),
      active: channel,
      playout: store.playout,
      channels: store.health?.channels,
      degraded: store.settings.status?.degraded ?? [],
      now: now(),
    }),
  );
  const playout = $derived(channel ? store.playout?.channels[channel] : undefined);
  const health = $derived(channel ? store.health?.channels?.find((c) => c.id === channel) : undefined);
</script>

<div class="monitors" data-testid="monitors" data-channel={channel ?? ''}>
  <ChannelTabs {tabs} onChoose={(id) => chooseChannel(id, store)} />
  {#if channel && origin}
    {#key `${store.generation}:${origin}:${channel}:${store.engine.token ?? ''}`}
      <div class="tiles">
        <PreviewMonitor channelId={channel} {origin} token={store.engine.token} cued={playout?.cued} onAir={onAirByLayer(playout)} />
        <ProgramMonitor
          channelId={channel}
          channelName={channelName(channel, store)}
          {origin}
          token={store.engine.token}
          overlay={programOverlay(health?.recovery)}
          showHealth={() => navigate({ screen: 'health', window: false })}
        />
      </div>
    {/key}
  {/if}
</div>

<style>
  .monitors {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .tiles {
    max-width:1320px;
    display: flex;
    gap: var(--space-4);
    align-items: flex-start;
  }
</style>
