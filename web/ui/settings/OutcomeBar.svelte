<script lang="ts">
  import { openDialog } from '../lib/ui.svelte.ts';
  import { settings as W } from '../wording/settings.ts';
  import type { Outcome } from './draft.ts';
  let { outcome, changes, running = null, onreload, ondiscard, onreapply, onfolder }: {
    outcome: Outcome | null; changes: number; running?: string | null; onreload: () => void;
    ondiscard: () => void; onreapply: () => void; onfolder?: () => void;
  } = $props();
  function details() {
    if (!outcome || outcome.kind === 'applied') return;
    void openDialog({ title: W.DETAILS_TITLE, body: [outcome.message], buttons: [{ id: 'close', label: W.CLOSE, isDefault: true }], cancelId: 'close' });
  }
</script>
{#if outcome && outcome.kind !== 'applied' && outcome.kind !== 'confirm'}
  <div class="outcome" class:warn={outcome.kind === 'stale'} role="alert" data-testid="outcome-bar">
    <span>{outcome.kind === 'stale' ? '▲' : '● !'}</span>
    <div class="message"><p>{outcome.message}</p>{#if running}<p>{running}</p>{/if}</div>
    {#if outcome.kind === 'stale'}
      <button type="button" onclick={onreload}>{W.OUTCOME_RELOAD_KEEP(changes)}</button>
      <button type="button" onclick={ondiscard}>{W.OUTCOME_DISCARD_MINE}</button>
    {:else if outcome.kind === 'failed' && outcome.row === 2 && onfolder}
      <button type="button" onclick={onfolder}>{W.OUTCOME_OPEN_FOLDER}</button>
    {:else if outcome.kind === 'failed' && outcome.row === 8}
      <button type="button" onclick={onreapply}>{W.OUTCOME_REAPPLY}</button>
      <button type="button" onclick={details}>{W.OUTCOME_DETAILS}</button>
    {:else}
      <button type="button" onclick={details}>{W.OUTCOME_DETAILS}</button>
    {/if}
  </div>
{/if}
<style>
  .outcome { display: flex; gap: var(--space-3); align-items: center; padding: var(--space-4); border: 1px solid var(--error); border-radius: var(--radius-panel); background: var(--error-tint); margin: var(--space-4) var(--space-6); }
  .outcome > span { color: var(--error); } .outcome.warn { border-color: var(--warn); background: var(--warn-tint); } .outcome.warn > span { color: var(--warn); }
  .message { flex: 1; } p { margin: 0; }
</style>
