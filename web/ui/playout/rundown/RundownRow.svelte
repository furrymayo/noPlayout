<script lang="ts">
  // One rundown row (UI.md §2.2; rev 4 p.6; tokens): Take ID 17/700 right-aligned in a 42 px
  // column, name 16/400, meta ("2 steps" / "0/2") in text-3, the ON AIR / PVW chip, the
  // channel chip ("VB"), the "!" of a missing graphic; on-air rows carry the red 3 px bar and
  // tint, cued rows the green ones, the selected row the 2 px focus outline. Row height 38.
  // Inline editors for the name and the Take ID (double-click the number, UI.md §2.7).
  import { playout as W } from '../../wording/playout.ts';
  import { mediaW as MW } from '../../wording/media.ts';
  import type { ItemRow } from './derive.ts';
  import InlineEdit from './InlineEdit.svelte';

  export interface TakeIdConflict {
    /** The 409's `title`, shown verbatim ("10 is already Scorebug."). */
    title: string;
    nextFree: number | null;
    holderItemId: string | null;
    holderName: string | null;
  }

  interface Props {
    row: ItemRow;
    editing: 'name' | 'takeId' | null;
    /** The editor's starting text (the typed number after a refused Take ID). */
    editValue?: string | null;
    conflict: TakeIdConflict | null;
    onselect: () => void;
    onmenu: (x: number, y: number) => void;
    oneditTakeId: () => void;
    oncommitName: (name: string) => void;
    oncommitTakeId: (text: string) => void;
    oncanceledit: () => void;
    onuseNextFree: (n: number) => void;
    onswap: (holderItemId: string) => void;
    ondragstart: (e: DragEvent) => void;
    ondragover: (e: DragEvent) => void;
    ondrop: (e: DragEvent) => void;
    ondragend: () => void;
    /** A drop indicator above / below this row while dragging. */
    dropMark: 'before' | 'after' | null;
  }
  let {
    row,
    editing,
    editValue = null,
    conflict,
    onselect,
    onmenu,
    oneditTakeId,
    oncommitName,
    oncommitTakeId,
    oncanceledit,
    onuseNextFree,
    onswap,
    ondragstart,
    ondragover,
    ondrop,
    ondragend,
    dropMark,
  }: Props = $props();

  function onContextMenu(e: MouseEvent) {
    e.preventDefault();
    onmenu(e.clientX, e.clientY);
  }

  function onMenuButton(e: MouseEvent) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onmenu(r.left, r.bottom + 2);
  }
</script>

<div
  class="row"
  class:on={row.tag === 'on'}
  class:pvw={row.tag === 'pvw'}
  class:selected={row.selected}
  class:missing={row.missing}
  class:editing={editing !== null}
  class:drop-before={dropMark === 'before'}
  class:drop-after={dropMark === 'after'}
  role="option"
  aria-selected={row.selected}
  tabindex="-1"
  data-testid="rundown-row"
  data-item-id={row.id}
  data-take-id={row.takeId}
  draggable={editing === null}
  onclick={() => editing === null && onselect()}
  onkeydown={(e) => { if (e.key === 'Enter' && editing === null) onselect(); }}
  oncontextmenu={onContextMenu}
  {ondragstart}
  {ondragover}
  {ondrop}
  {ondragend}
>
  {#if editing === 'takeId'}
    <div class="takeid-edit" class:error={conflict !== null}>
      <InlineEdit value={editValue ?? String(row.takeId)} kind="number" width="54px" testid="takeid-edit" oncommit={oncommitTakeId} oncancel={oncanceledit} />
    </div>
  {:else}
    <button type="button" class="takeid num" data-testid="row-takeid" title={W.MENU_TAKE_ID} ondblclick={(e) => { e.stopPropagation(); oneditTakeId(); }}>
      {row.takeId}
    </button>
  {/if}

  {#if editing === 'name'}
    <div class="name-edit">
      <InlineEdit value={editValue ?? row.name} testid="name-edit" oncommit={oncommitName} oncancel={oncanceledit} />
    </div>
  {:else}
    <span class="name" data-testid="row-name">{row.name}</span>
  {/if}

  <span class="right">
    {#if Object.keys(row.item.links).length}<span class="meta" data-testid="row-linked">⇄</span>{/if}
    {#if row.missing}
      <span class="bang" title={W.MISSING_HOVER} data-testid="row-missing">{W.MISSING_MARK}</span>
    {/if}
    {#if row.meta}
      <span class="meta num" data-testid="row-meta">{row.meta}</span>
    {/if}
    {#if row.chip}
      <span class="chip channel" data-testid="row-chip">{row.chip}</span>
    {/if}
    {#if row.tag === 'on'}
      <span class="chip tag-on" data-testid="row-tag">{W.TAG_ON_AIR}</span>
    {:else if row.tag === 'pvw'}
      <span class="chip tag-pvw" data-testid="row-tag">{W.TAG_PVW}</span>
    {/if}
    {#if row.media}<span class="media-tag {row.media.tone}" title={row.media.hover} data-testid="row-media" data-tone={row.media.tone}>{row.media.tone === 'error' ? '● !' : '▲'} {MW.TAG}</span>{/if}
    <button type="button" class="quiet more" aria-label={W.ROW_MENU} data-testid="row-menu" onclick={onMenuButton}>⋯</button>
  </span>
</div>

{#if editing === 'takeId' && conflict}
  <div class="conflict" data-testid="takeid-conflict">
    <span class="light error">!</span>
    <span class="conflict-text">{conflict.title}</span>
    {#if conflict.nextFree !== null}
      <button type="button" data-testid="use-next-free" onclick={() => onuseNextFree(conflict.nextFree as number)}>{W.USE_NEXT_FREE(conflict.nextFree)}</button>
    {/if}
    {#if conflict.holderItemId !== null && conflict.holderName !== null}
      <button type="button" data-testid="swap" onclick={() => onswap(conflict.holderItemId as string)}>{W.SWAP_WITH(conflict.holderName)}</button>
    {/if}
  </div>
{/if}

<style>
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--rundown-row-height);
    padding: 0 var(--space-2) 0 var(--space-3);
    border-left: 3px solid transparent;
    cursor: default;
    user-select: none;
    transition: background-color var(--transition);
  }
  .row:hover {
    background: var(--surface-3);
  }
  .row.on {
    border-left-color: var(--tally-program);
    background: var(--tally-program-tint);
  }
  .row.pvw {
    border-left-color: var(--tally-preview);
    background: var(--tally-preview-tint);
  }
  .row.selected {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .row.missing .name,
  .row.missing .takeid {
    opacity: 0.75;
  }
  .row.drop-before::before,
  .row.drop-after::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    height: 2px;
    background: var(--focus);
  }
  .row.drop-before::before {
    top: -1px;
  }
  .row.drop-after::after {
    bottom: -1px;
  }
  .takeid {
    width: 42px;
    height: 28px;
    flex: none;
    padding: 0;
    border: none;
    background: none;
    text-align: right;
    font-size: var(--size-take-id);
    font-weight: 700;
    color: var(--text);
    cursor: default;
  }
  .takeid-edit {
    width: 54px;
    flex: none;
  }
  .takeid-edit.error :global(input) {
    border-color: var(--error);
  }
  .name {
    flex: 1;
    min-width: 0;
    font-size: var(--size-row-name);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name-edit {
    flex: 1;
    min-width: 0;
  }
  .right {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex: none;
  }
  .meta {
    font-size: var(--size-small);
    color: var(--text-3);
  }
  .bang {
    color: var(--error);
    font-weight: 800;
  }
  .chip.channel {
    border: 1px solid var(--border-strong);
    color: var(--text-2);
  }
  .chip.tag-on {
    background: var(--tally-program);
    color: var(--tally-program-ink);
  }
  .chip.tag-pvw {
    background: var(--tally-preview);
    color: var(--tally-preview-ink);
  }
  .media-tag { font-size:var(--size-small); } .media-tag.error { color:var(--error); } .media-tag.warn { color:var(--warn); }
  .more {
    width: 24px;
    height: 24px;
    padding: 0;
    color: var(--text-3);
    opacity: 0;
  }
  .row:hover .more,
  .row:focus-within .more {
    opacity: 1;
  }
  .conflict {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding: 6px var(--space-3) 8px 18px;
    font-size: var(--size-small);
  }
  .conflict-text {
    color: var(--error);
  }
</style>
