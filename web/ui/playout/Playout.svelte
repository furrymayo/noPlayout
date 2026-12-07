<script lang="ts">
  // U1 owns this screen (`m4/u1-rundown-transport`). This stub renders only the existing
  // Program monitor for the first channel so the shell has something behind the top bar.
  // TODO(M4-U1): replace with the Playout grid (rundown, monitors, strip, data, transport).
  import ProgramMonitor from './monitors/ProgramMonitor.svelte';
  import { channelIds, channelName, store } from '../lib/store.svelte.ts';
  import { wsOrigin } from '../lib/routes.ts';
  import { navigate } from '../shell/router.ts';

  const first = $derived(channelIds(store)[0] ?? null);
  const origin = $derived(store.engine.origin ? wsOrigin(store.engine.origin) : null);
</script>

<div class="playout">
  {#if first && origin}
    {#key `${first}:${store.engine.token ?? ''}`}
      <ProgramMonitor
        channelId={first}
        channelName={channelName(first, store)}
        {origin}
        token={store.engine.token}
        showHealth={() => navigate({ screen: 'health', window: false })}
      />
    {/key}
  {/if}
</div>

<style>
  .playout {
    padding: var(--space-5);
  }
</style>
