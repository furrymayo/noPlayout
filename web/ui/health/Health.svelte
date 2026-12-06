<script lang="ts">
  // U3 owns this screen (`m4/u3-setup-settings-health`). This stub keeps today's Health panel
  // reachable from ⚙ → Health and the output lights. TODO(M4-U3): Recovery block, Remote
  // control, Events, Reset counters, Open in window.
  import HealthPanel from '../HealthPanel.svelte';
  import { call } from '../lib/api.ts';
  import { store } from '../lib/store.svelte.ts';
  import Page from '../shell/Page.svelte';
  import { shell as W } from '../wording/shell.ts';

  async function checkAgain() {
    for (const ch of store.health?.channels ?? []) {
      await call('outputsNdiCheck', { body: { channel: ch.id } });
    }
  }
</script>

<Page title={W.PAGE_HEALTH}>
  {#if store.health}
    <HealthPanel health={store.health} {checkAgain} />
  {/if}
</Page>
