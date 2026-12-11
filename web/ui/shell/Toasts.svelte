<script lang="ts">
  // The toast layer (ADR 0131 / ADR-E): bottom-right stack; amber for "something to know",
  // red for an error, neutral otherwise. An optional action button ("Show backup").
  import { shell as W } from '../wording/shell.ts';
  import { dismissToast, ui } from '../lib/ui.svelte.ts';
  function placement(node: HTMLElement) {
    const measure = () => {
      const panel = document.querySelector('[data-testid="variables-panel"], [data-testid="variables-rail"]')?.getBoundingClientRect();
      const transport = document.querySelector('[data-testid="transport"]')?.getBoundingClientRect();
      node.style.right = `${panel ? window.innerWidth - panel.left + 16 : 16}px`;
      node.style.bottom = `${transport ? window.innerHeight - transport.top + 16 : 16}px`;
    };
    const resize = new ResizeObserver(measure); resize.observe(document.body);
    const changes = new MutationObserver(measure); changes.observe(document.body, { childList:true, subtree:true });
    window.addEventListener('resize', measure); queueMicrotask(measure);
    return { destroy() { resize.disconnect(); changes.disconnect(); window.removeEventListener('resize', measure); } };
  }
</script>

<div class="toasts" use:placement aria-live="polite" data-testid="toasts">
  {#each ui.toasts as t (t.id)}
    <div class="toast {t.tone}" role="status" data-testid="toast">
      <div class="text">
        {#if t.headline}<b>{t.headline}</b><div class="line">{t.text.slice(t.headline.length).trimStart()}</div>{:else}<div>{t.text}</div>{/if}
        {#each t.lines ?? [] as line, i (i)}
          <div class="line">{line}</div>
        {/each}
      </div>
      {#if t.action}
        <button type="button" onclick={() => { t.action?.run(); dismissToast(t.id); }}>{t.action.label}</button>
      {/if}
      <button type="button" class="quiet close" aria-label={W.TOAST_DISMISS} onclick={() => dismissToast(t.id)}>✕</button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: var(--space-5);
    bottom: calc(var(--transport-height) + var(--space-5));
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    z-index: 40;
    max-width: min(520px, calc(100vw - 64px));
  }
  .toast {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-left-width: 3px;
    border-radius: var(--radius-panel);
    font-size: var(--size-body);
  }
  .toast.warn {
    border-left-color: var(--warn);
    background: var(--warn-tint);
  }
  .toast.error {
    border-left-color: var(--error);
    background: var(--error-tint);
  }
  .text {
    flex: 1;
  }
  .line {
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .close {
    width: 28px;
    padding: 0;
    color: var(--text-3);
  }
</style>
