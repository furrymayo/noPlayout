<script lang="ts">
  // `+ Add` → the library picker (UI.md §2.2; m4-wording §2): search, thumbnails, "Add to
  // rundown"; empty library → "No graphics in the library yet." + Import; Import OGraf package
  // from here too. Thumbnails come from the OGraf Server API's thumbnail route with the token.
  import { store } from '../../lib/store.svelte.ts';
  import { thumbnailUrl } from '../../lib/routes.ts';
  import type { GraphicEntry } from '../../lib/types.ts';
  import { shell as S } from '../../wording/shell.ts';
  import { playout as W } from '../../wording/playout.ts';
  import Modal from '../Modal.svelte';
  import { filterGraphics, library, thumbnailFile } from './library.svelte.ts';

  interface Props {
    onadd: (entry: GraphicEntry) => void;
    onimport: () => void;
    onclose: () => void;
  }
  let { onadd, onimport, onclose }: Props = $props();

  let search = $state('');
  let picked = $state<string | null>(null);
  const graphics = $derived(library.graphics ?? []);
  const shown = $derived(filterGraphics(graphics, search));
  const chosen = $derived(shown.find((g) => g.id === picked) ?? null);

  function thumb(g: GraphicEntry): string | null {
    const file = thumbnailFile(g);
    const origin = store.engine.origin;
    return file && origin ? thumbnailUrl(origin, g.id, file, store.engine.token) : null;
  }

  function add() {
    if (chosen) onadd(chosen);
  }
</script>

<Modal title={W.PICKER_TITLE} {onclose} onenter={add} width={820} testid="library-picker">
  {#if library.graphics !== null && graphics.length === 0}
    <div class="empty" data-testid="picker-empty">
      <p>{W.PICKER_EMPTY}</p>
      <button type="button" class="primary" onclick={onimport}>{W.PICKER_IMPORT}</button>
    </div>
  {:else}
    <input type="search" placeholder={W.PICKER_SEARCH} bind:value={search} data-testid="picker-search" />
    {#if shown.length === 0 && search.trim()}
      <p class="none" data-testid="picker-no-match">{W.PICKER_NO_MATCH(search.trim())}</p>
    {/if}
    <div class="grid" role="listbox" aria-label={W.PICKER_TITLE}>
      {#each shown as g (g.id)}
        {@const src = thumb(g)}
        <div
          class="card"
          class:picked={g.id === picked}
          role="option"
          aria-selected={g.id === picked}
          tabindex="0"
          data-testid="picker-card"
          onclick={() => (picked = g.id)}
          ondblclick={() => { picked = g.id; add(); }}
          onkeydown={(e) => { if (e.key === ' ') { e.preventDefault(); picked = g.id; } }}
        >
          <div class="thumb checkerboard">
            {#if src}<img {src} alt="" loading="lazy" />{/if}
          </div>
          <div class="name">{g.name}</div>
          {#if g.description}<div class="desc">{g.description}</div>{/if}
        </div>
      {/each}
    </div>
  {/if}
  {#snippet buttons()}
    {#if library.graphics !== null && graphics.length > 0}
      <button type="button" class="left" onclick={onimport}>{W.PICKER_IMPORT}</button>
    {/if}
    <button type="button" onclick={onclose}>{S.BUTTON_CANCEL}</button>
    {#if library.graphics !== null && graphics.length > 0}
      <button type="button" class="primary" data-testid="picker-add" disabled={!chosen} onclick={add}>{W.PICKER_ADD}</button>
    {/if}
  {/snippet}
</Modal>

<style>
  input[type='search'] {
    width: 100%;
    margin-bottom: var(--space-3);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: var(--space-3);
    max-height: 52vh;
    overflow: auto;
    padding: 2px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface-1);
    cursor: default;
  }
  .card:hover {
    background: var(--surface-3);
  }
  .card.picked {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .thumb {
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-control);
    overflow: hidden;
    --checker-size: 8px;
  }
  .thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .name {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .desc {
    font-size: var(--size-small);
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-6) 0;
    color: var(--text-2);
  }
  .empty p {
    margin: 0;
  }
  .none {
    color: var(--text-2);
  }
  .left {
    margin-right: auto;
  }
</style>
