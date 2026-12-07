<script lang="ts">
  // A custom modal (U1): the shell's dialog look (tokens: `--surface-2`, radius 12, the one
  // shadow over the scrim) for content the queue's `DialogSpec` cannot hold (the Renumber and
  // Target forms, the library picker, the restore prompt). While open it counts as a dialog
  // for the hotkey layer (`holdModal`), so digits, Space and Esc never reach the transport.
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { holdModal } from '../lib/ui.svelte.ts';

  interface Props {
    title: string;
    /** Esc / the scrim; absent = the modal must be answered (the restore prompt). */
    onclose?: () => void;
    /** Enter outside a text field. */
    onenter?: () => void;
    width?: number;
    testid?: string;
    children: Snippet;
    buttons?: Snippet;
  }
  let { title, onclose, onenter, width = 560, testid = 'modal', children, buttons }: Props = $props();

  let el = $state<HTMLDivElement | null>(null);

  onMount(() => {
    const release = holdModal();
    queueMicrotask(() => {
      const first = el?.querySelector<HTMLElement>('input, select, textarea, [data-autofocus]');
      (first ?? el)?.focus();
    });
    return release;
  });

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (onclose) {
        e.preventDefault();
        e.stopPropagation();
        onclose();
      }
    } else if (e.key === 'Enter' && onenter) {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'TEXTAREA' || t.tagName === 'BUTTON')) return;
      e.preventDefault();
      e.stopPropagation();
      onenter();
    }
  }
</script>

<div class="scrim" role="presentation" onclick={() => onclose?.()}></div>
<div
  class="modal"
  role="dialog"
  aria-modal="true"
  aria-label={title}
  data-testid={testid}
  tabindex="-1"
  bind:this={el}
  style:width="min({width}px, calc(100vw - 48px))"
  onkeydown={onKeydown}
>
  <h2>{title}</h2>
  <div class="content">
    {@render children()}
  </div>
  {#if buttons}
    <div class="buttons">
      {@render buttons()}
    </div>
  {/if}
</div>

<style>
  .scrim {
    z-index: 50;
  }
  .modal {
    position: fixed;
    z-index: 51;
    left: 50%;
    top: 40%;
    transform: translate(-50%, -50%);
    padding: var(--space-6);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-dialog);
    box-shadow: var(--dialog-shadow);
    outline: none;
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--size-panel-title);
    font-weight: 600;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-5);
  }
  .buttons :global(button) {
    height: var(--control-height-dialog);
    padding: 0 var(--space-5);
    font-size: var(--size-body);
    font-weight: 600;
  }
</style>
