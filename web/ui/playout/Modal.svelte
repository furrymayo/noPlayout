<script lang="ts">
  // A custom modal (U1): the shell's dialog look (tokens: `--surface-2`, radius 12, the one
  // shadow over the scrim) for content the queue's `DialogSpec` cannot hold (the Renumber and
  // Target forms, the library picker, the restore prompt). While open it counts as a dialog
  // for the hotkey layer (`holdModal`), so digits, Space and Esc never reach the transport.
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { holdModal, ui } from '../lib/ui.svelte.ts';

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

  function focusables(): HTMLElement[] {
    return [...(el?.querySelectorAll<HTMLElement>('input:not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [tabindex="0"]') ?? [])];
  }
  function focusDefault() {
    const first = el?.querySelector<HTMLElement>('input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [data-autofocus]');
    (first ?? el)?.focus();
  }
  function isTop() {
    return ui.dialogs.length === 0 && [...document.querySelectorAll('[data-custom-modal]')].at(-1) === el;
  }
  onMount(() => {
    const previous = document.activeElement as HTMLElement | null;
    const release = holdModal(() => onclose?.());
    const guard = (e: FocusEvent) => {
      if (isTop() && e.target instanceof Node && !el?.contains(e.target)) focusDefault();
    };
    document.addEventListener('focusin', guard);
    queueMicrotask(() => { if (el?.isConnected && isTop()) focusDefault(); });
    return () => {
      release();
      document.removeEventListener('focusin', guard);
      queueMicrotask(() => { if (previous?.isConnected && !ui.dialogs.length) previous.focus(); });
    };
  });

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || !isTop()) return;
    if (e.key === 'Tab') {
      const fields = focusables();
      const index = fields.indexOf(document.activeElement as HTMLElement);
      const next = e.shiftKey ? (index <= 0 ? fields.length - 1 : index - 1) : (index + 1) % fields.length;
      e.preventDefault();
      e.stopPropagation();
      (fields[next] ?? el)?.focus();
    } else if (e.key === 'Escape') {
      if (onclose) {
        e.preventDefault();
        e.stopPropagation();
        onclose();
      }
    } else if (e.key === 'Enter' && onenter) {
      if (e.ctrlKey || e.shiftKey || e.altKey || e.metaKey) return;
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
  data-custom-modal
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
