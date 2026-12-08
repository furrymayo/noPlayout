<script lang="ts">
  // An On-air note on a chip (UI.md §2.9 "On-air notes", rev 4 p.9/p.10): the amber tag before
  // [■] ("▲ clock may be up to 8 min 2 s behind", "+1" when there are more); a click opens the
  // card with every note's full text, the boxed "Setting the clock fixes…" sentence,
  // `[ Set clock… ]` when the graphic has a pinned clock action, and `[ Open Health ]`. A note
  // ends only when its instance ends (OUT, CLEAR, re-take): nothing here clears it.
  import { shellActions } from '../../lib/actions.svelte.ts';
  import { recovery as R } from '../../wording/recovery.ts';
  import type { Note } from './recovery.ts';
  import type { PinnedAction } from './strip.ts';

  let {
    notes,
    tags,
    setClock = null,
    onSetClock,
    onOpenHealth,
  }: {
    notes: Note[];
    tags: { first: string; more: string | null };
    /** The chip's pinned "Set clock…"-like action, offered on a clock note. */
    setClock?: PinnedAction | null;
    onSetClock?: (action: PinnedAction) => void;
    onOpenHealth: () => void;
  } = $props();

  let open = $state(false);
  let card = $state<HTMLElement | null>(null);
  function close() { open = false; shellActions.focusRundown?.(); }
  $effect(() => {
    const el = card;
    if (!el) return;
    el.focus();
    el.addEventListener('noplayout:inline-cancel', close);
    return () => el.removeEventListener('noplayout:inline-cancel', close);
  });
  const offerSetClock = $derived(setClock !== null && notes.some((n) => n.setClock));
</script>

{#if notes.length > 0}
  <span class="wrap">
    <button type="button" class="fl" class:err={notes[0]?.kind === 'quarantined'} data-testid="note-tag" onclick={() => (open = !open)}>{tags.first}</button>
    {#if tags.more}
      <button type="button" class="fl more" data-testid="note-more" onclick={() => (open = !open)}>{tags.more}</button>
    {/if}
    {#if open}
      <div class="scrim-clear" role="presentation" onclick={() => (open = false)}></div>
      <div class="card" role="dialog" data-inline-dialog tabindex="-1" bind:this={card} onkeydown={(e) => { if (!e.defaultPrevented && e.key === 'Escape') { e.preventDefault(); close(); } }} aria-label={notes[0]?.title} data-testid="note-card">
        {#each notes as n, i (i)}
          <div class="note" class:later={i > 0}>
            <div class="title">{n.title}</div>
            {#each n.body as p, j (j)}
              <p>{p}</p>
            {/each}
            {#if n.now}<p><b>{n.now.split(':')[0]}:</b>{n.now.slice(n.now.indexOf(':') + 1)}</p>{/if}
            {#if n.inBreak}<p><b>{n.inBreak.split(':')[0]}:</b>{n.inBreak.slice(n.inBreak.indexOf(':') + 1)}</p>{/if}
            {#if n.box}<div class="box">{n.box}</div>{/if}
          </div>
        {/each}
        <div class="buttons">
          {#if offerSetClock && setClock}
            <button type="button" onclick={() => { open = false; onSetClock?.(setClock); }}>{setClock.label}</button>
          {/if}
          <button type="button" onclick={() => { open = false; onOpenHealth(); }}>{R.NOTE_OPEN_HEALTH}</button>
        </div>
      </div>
    {/if}
  </span>
{/if}

<style>
  .wrap {
    position: relative;
    display: inline-flex;
    gap: 6px;
  }
  .fl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
    border-radius: var(--radius-chip);
    background: var(--warn-tint);
    border: 1px solid var(--warn);
    color: var(--warn);
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .fl.err {
    background: var(--error-tint);
    border-color: var(--error);
    color: var(--error);
  }
  .fl.more {
    padding: 0 6px;
  }
  .scrim-clear {
    position: fixed;
    inset: 0;
    z-index: 29;
  }
  .card {
    position: absolute;
    left: 0;
    top: calc(100% + 10px);
    z-index: 30;
    width: 700px;
    max-width: calc(100vw - 48px);
    padding: 16px 18px;
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    box-shadow: var(--dialog-shadow);
    font-size: 15px;
    line-height: 1.5;
    color: var(--text-2);
    text-align: left;
    white-space: normal;
    font-weight: 400;
  }
  .note.later {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .title {
    font-size: 16px;
    font-weight: 700;
    color: var(--warn);
    margin-bottom: 6px;
  }
  p {
    margin: 0 0 6px;
  }
  b {
    color: var(--text);
  }
  .box {
    margin-top: 8px;
    padding: 10px 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--surface-1);
  }
  .buttons {
    display: flex;
    gap: 10px;
    margin-top: 12px;
  }
</style>
