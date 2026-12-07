<script lang="ts">
  // A full-page view's frame (UI.md §4: title, ✕ closes; Esc closes unless a dialog is up).
  // Owners of a page (U3) pass `beforeClose` to ask about unapplied changes.
  import type { Snippet } from 'svelte';
  import { ui } from '../lib/ui.svelte.ts';
  import { shell as W } from '../wording/shell.ts';
  import { navigate } from './router.ts';

  interface Props {
    title: string;
    /** Return `false` to keep the page open (e.g. "Discard 2 changes?" answered Keep editing). */
    beforeClose?: () => Promise<boolean> | boolean;
    children?: Snippet;
    aside?: Snippet;
  }
  let { title, beforeClose, children, aside }: Props = $props();

  async function close() {
    if (beforeClose && !(await beforeClose())) return;
    navigate({ screen: 'playout' });
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && !e.defaultPrevented && ui.dialogs.length === 0) {
      e.preventDefault();
      void close();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<section class="page" data-testid="page">
  <header>
    <h1>{title}</h1>
    {#if aside}{@render aside()}{/if}
    <button type="button" class="quiet close" aria-label={W.PAGE_CLOSE} onclick={close}>✕</button>
  </header>
  <div class="content">
    {#if children}{@render children()}{/if}
  </div>
</section>

<style>
  .page {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-6) var(--space-3);
  }
  h1 {
    margin: 0;
    flex: 1;
    font-size: var(--size-screen-title);
    font-weight: 700;
  }
  .close {
    width: var(--control-height);
    padding: 0;
    font-size: 16px;
    color: var(--text-2);
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 var(--space-6) var(--space-6);
  }
</style>
