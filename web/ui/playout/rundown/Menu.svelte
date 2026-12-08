<script lang="ts">
  // A row's ⋯ / right-click menu (UI.md §2.2): a popup at a point, closed by a click outside
  // or Esc. Items are `{id, label, hint?}`; `separator: true` draws a rule.
  import { onMount } from 'svelte';
  import { holdModal } from '../../lib/ui.svelte.ts';

  // A popup owns Escape, digits and transport keys until dismissed.
  onMount(() => holdModal(() => onclose()));

  export interface MenuItem {
    id: string;
    label?: string;
    /** A key hint at the right ("Ctrl+D"). */
    hint?: string;
    separator?: boolean;
  }

  interface Props {
    items: MenuItem[];
    x: number;
    y: number;
    onpick: (id: string) => void;
    onclose: () => void;
  }
  let { items, x, y, onpick, onclose }: Props = $props();

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />
<div class="scrim-clear" role="presentation" onclick={onclose} oncontextmenu={(e) => { e.preventDefault(); onclose(); }}></div>
<div class="menu" role="menu" data-testid="menu" style:left="{x}px" style:top="{y}px">
  {#each items as item (item.id)}
    {#if item.separator}
      <div class="sep"></div>
    {:else}
      <button type="button" role="menuitem" onclick={() => onpick(item.id)}>
        <span>{item.label}</span>
        {#if item.hint}<span class="hint">{item.hint}</span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .scrim-clear {
    position: fixed;
    inset: 0;
    z-index: 30;
  }
  .menu {
    position: fixed;
    z-index: 31;
    min-width: 200px;
    display: flex;
    flex-direction: column;
    padding: var(--space-1);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
  }
  .menu button {
    display: flex;
    justify-content: space-between;
    gap: var(--space-4);
    height: var(--control-height);
    border: none;
    background: none;
    text-align: left;
    font-size: var(--size-body);
    padding: 0 var(--space-3);
  }
  .menu button:hover {
    background: var(--surface-3);
  }
  .hint {
    color: var(--text-3);
    font-size: var(--size-small);
  }
  .sep {
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--border);
  }
</style>
