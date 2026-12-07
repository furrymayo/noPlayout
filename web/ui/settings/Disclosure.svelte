<script lang="ts">
  // "▸ Advanced" (UI.md §0.1 A): collapsed every time the screen opens, never kept open across
  // launches. The collapsed line can carry a summary ("· Fill type: Unshaped (straight)").
  import type { Snippet } from 'svelte';

  interface Props {
    label: string;
    summary?: string | null;
    /** Opened by the owner (e.g. Remote control while the port is in use). */
    open?: boolean;
    children?: Snippet;
  }
  let { label, summary = null, open = $bindable(false), children }: Props = $props();
</script>

<div class="disclosure" class:open>
  <button type="button" class="quiet toggle" aria-expanded={open} onclick={() => (open = !open)}>
    <span class="caret">{open ? '▾' : '▸'}</span>
    <span class="label-text">{label}</span>
    {#if !open && summary}<span class="summary">· {summary}</span>{/if}
  </button>
  {#if open}
    <div class="body">
      {#if children}{@render children()}{/if}
    </div>
  {/if}
</div>

<style>
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0;
    height: auto;
    font-size: var(--size-small);
    color: var(--text-2);
  }
  .toggle:hover {
    background: none;
    color: var(--text);
  }
  .caret {
    width: 10px;
    color: var(--text-3);
  }
  .label-text {
    font-weight: 600;
  }
  .summary {
    color: var(--text-3);
  }
  .body {
    margin-top: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-control);
  }
</style>
