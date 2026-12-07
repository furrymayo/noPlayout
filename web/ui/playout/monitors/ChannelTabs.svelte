<script lang="ts">
  // Channel tabs (UI.md §2.2 "Channel tabs", §2.9 "Channel tab ▲", rev 4 p.6/p.7): shown only
  // with more than one channel; a red dot marks graphics on air, an amber ▲ a channel whose
  // standby light is amber, `● !` a channel a degraded settings step names. Tabs follow the
  // selected item (`channel.svelte.ts`).
  import type { TabModel } from './monitors.ts';
  import { strip as W } from '../../wording/strip.ts';

  let { tabs, onChoose }: { tabs: TabModel[]; onChoose: (id: string) => void } = $props();
</script>

{#if tabs.length > 1}
  <div class="tabs" role="tablist" aria-label={W.TABS_LABEL} data-testid="channel-tabs">
    {#each tabs as t (t.id)}
      <button
        type="button"
        role="tab"
        class="tab"
        class:on={t.active}
        aria-selected={t.active}
        data-testid="tab-{t.id}"
        data-on-air={t.onAir}
        data-warn={t.warn}
        data-degraded={t.degraded}
        onclick={() => onChoose(t.id)}
      >
        {t.name}
        {#if t.onAir}<span class="reddot" title={W.TAB_ON_AIR}></span>{/if}
        {#if t.warn}<span class="light warn" aria-label="▲"></span>{/if}
        {#if t.degraded}<span class="light error" title={W.TAB_DEGRADED}>!</span>{/if}
      </button>
    {/each}
    <span class="spacer"></span>
    <span class="note">{W.TABS_NOTE}</span>
  </div>
{/if}

<style>
  .tabs {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .tab {
    height: 34px;
    padding: 0 16px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text-2);
    font-size: 14px;
    font-weight: 600;
  }
  .tab.on {
    background: var(--surface-3);
    color: var(--text);
    border-color: var(--border-strong);
  }
  .reddot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--tally-program);
  }
  .spacer {
    flex: 1;
  }
  .note {
    font-size: var(--size-small);
    color: var(--text-3);
  }
</style>
