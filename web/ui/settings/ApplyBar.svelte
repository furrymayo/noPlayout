<script lang="ts">
  import { settings as W } from '../wording/settings.ts';
  let { changes, errors, busy, onapply, ondiscard }: { changes: number; errors: number; busy: boolean; onapply: () => void; ondiscard: () => void } = $props();
</script>
<footer class="apply-bar" data-testid="apply-bar">
  <span>{W.CHANGES(changes)}</span>
  {#if errors}<span class="error">· {W.FIX_ERRORS(errors)}</span>{/if}
  <span class="spacer"></span>
  <button type="button" onclick={ondiscard} disabled={busy || changes === 0}>{W.DISCARD}</button>
  <button type="button" class="primary" onclick={onapply} disabled={busy || changes === 0 || errors > 0}>{W.APPLY}</button>
</footer>
<style>
  .apply-bar { display: flex; align-items: center; gap: var(--space-3); padding: var(--space-4) var(--space-6); border-top: 1px solid var(--border); background: var(--surface-1); }
  .error { color: var(--error); } .spacer { flex: 1; }
</style>
