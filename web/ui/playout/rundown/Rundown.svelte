<script lang="ts">
  // The rundown panel (UI.md §2.1–§2.2, §2.5, §2.7; rev 4 p.6; tokens: width 400, row 38).
  // Groups collapse, rows carry Take ID / name / steps / tags / "VB" / "!", select = cue, drag
  // shows a drop indicator until the engine answers (ADR-B), ⋯ menus, inline rename and Take
  // ID edit with the duplicate-number options, Ctrl+D duplicate, Ctrl+Z / Ctrl+Shift+Z undo
  // and redo, delete per m4-wording Q3, the empty-show state. Every change is an edit applied
  // from the response; the rows themselves are the `derive.ts` output the owner passes in.
  import { undoUnlink } from '../data/link/model.ts';
  import { ApiError } from '../../lib/api.ts';
  import { isFieldElement } from '../../lib/hotkeys.ts';
  import { channelName, store } from '../../lib/store.svelte.ts';
  import type { ItemId, RenumberScope, RundownItem } from '../../lib/types.ts';
  import { modalOpen, openDialog, toast } from '../../lib/ui.svelte.ts';
  import { shell as S } from '../../wording/shell.ts';
  import { itemLabel, onAirPlaces, playout as W } from '../../wording/playout.ts';
  import { cueItem, edit, redo, sendTransport, undo } from '../actions.ts';
  import { ensureManifest } from '../library/library.svelte.ts';
  import type { GroupRow, ItemRow, Row } from './derive.ts';
  import { type DropMark, markFor, moveFor } from './drag.ts';
  import Menu, { type MenuItem } from './Menu.svelte';
  import RundownRow, { type TakeIdConflict } from './RundownRow.svelte';

  interface Props {
    rows: Row[];
    /** The show has no items (UI.md §2.5 empty state). */
    empty: boolean;
    selectedId: ItemId | null;
    onadd: () => void;
    onimport: () => void;
    onrenumber: (scope: RenumberScope) => void;
    ontarget: (item: RundownItem) => void;
    /** Collapse an auto-expanded view group without writing a no-op show edit. */
    oncollapse?: (id: string) => boolean;
  }
  let { rows, empty, selectedId, onadd, onimport, onrenumber, ontarget, oncollapse }: Props = $props();

  let panel = $state<HTMLDivElement | null>(null);
  let editing = $state<{ id: ItemId; field: 'name' | 'takeId'; value: string } | null>(null);
  let conflict = $state<TakeIdConflict | null>(null);
  let editKey = $state(0);
  let menu = $state<{ kind: 'item' | 'group'; id: string; x: number; y: number } | null>(null);
  let dragging = $state<ItemId | null>(null);
  let dropMark = $state<DropMark | null>(null);

  export function focus(): void {
    panel?.focus();
  }

  const itemMenu: MenuItem[] = [
    { id: 'rename', label: W.MENU_RENAME },
    { id: 'takeId', label: W.MENU_TAKE_ID },
    { id: 'target', label: W.MENU_TARGET },
    { id: 'duplicate', label: W.MENU_DUPLICATE, hint: W.MENU_DUPLICATE_KEY },
    { id: 'sep', separator: true },
    { id: 'delete', label: W.MENU_DELETE },
  ];
  const groupMenu: MenuItem[] = [
    { id: 'renameGroup', label: W.MENU_RENAME_GROUP },
    { id: 'deleteGroup', label: W.MENU_DELETE_GROUP },
    { id: 'renumber', label: W.MENU_RENUMBER },
  ];

  const itemRows = $derived(rows.filter((r): r is ItemRow => r.kind === 'item'));

  // Manifests give the "2 steps" meta; read once per graphic.
  $effect(() => {
    for (const r of itemRows) void ensureManifest(r.item.graphic.id);
  });

  const selectedVisible = $derived(selectedId !== null && rows.some((r) => r.kind === 'item' && r.id === selectedId));
  // A primitive visibility dependency retries exactly once after its group expands.
  $effect(() => {
    if (!selectedId || !selectedVisible || !panel) return;
    const el = panel.querySelector<HTMLElement>(`[data-item-id="${selectedId}"]`);
    el?.scrollIntoView?.({ block: 'nearest' });
  });

  function itemOf(id: ItemId): RundownItem | null {
    return itemRows.find((r) => r.id === id)?.item ?? null;
  }

  function startEdit(id: ItemId, field: 'name' | 'takeId') {
    const item = itemOf(id);
    if (!item) return;
    conflict = null;
    editKey += 1;
    editing = { id, field, value: field === 'name' ? item.name : String(item.takeId) };
  }

  function stopEdit() {
    editing = null;
    conflict = null;
    panel?.focus();
  }

  async function commitName(id: ItemId, text: string) {
    const item = itemOf(id);
    const name = text.trim();
    stopEdit();
    if (!item || !name || name === item.name) return;
    await edit({ op: 'renameItem', itemId: id, name });
  }

  async function commitTakeId(id: ItemId, text: string) {
    const item = itemOf(id);
    if (!item) return stopEdit();
    const t = text.trim();
    if (!/^\d+$/.test(t) || Number(t) < 1 || Number(t) > 9999) {
      return keepEditing(id, t, { title: W.TAKE_ID_RANGE, nextFree: null, holderItemId: null, holderName: null });
    }
    const takeId = Number(t);
    if (takeId === item.takeId) return stopEdit();
    try {
      await edit({ op: 'setTakeId', itemId: id, takeId }, { quiet: true });
      stopEdit();
    } catch (e) {
      if (e instanceof ApiError && e.kind === 'conflict') {
        const p = e.problem;
        keepEditing(id, t, {
          title: e.title,
          nextFree: typeof p.nextFree === 'number' ? p.nextFree : null,
          holderItemId: typeof p.holderItemId === 'string' ? p.holderItemId : null,
          holderName: typeof p.holderName === 'string' ? p.holderName : null,
        });
      } else {
        stopEdit();
        if (e instanceof ApiError) toast(e.title, { tone: 'error' });
      }
    }
  }

  /** A refused Take ID: the field stays open with the typed number and the inline options. */
  function keepEditing(id: ItemId, value: string, c: TakeIdConflict) {
    conflict = c;
    editKey += 1;
    editing = { id, field: 'takeId', value };
  }

  async function useNextFree(id: ItemId, n: number) {
    stopEdit();
    await edit({ op: 'setTakeId', itemId: id, takeId: n });
  }

  async function swap(id: ItemId, holder: ItemId) {
    stopEdit();
    await edit({ op: 'swapTakeIds', a: id, b: holder });
  }

  async function duplicate(id: ItemId) {
    await edit({ op: 'duplicate', itemId: id });
  }

  /** m4-wording Q3: cued-only deletes at once; on air asks and keeps the graphic on air. */
  async function remove(id: ItemId) {
    const item = itemOf(id);
    if (!item) return;
    const label = itemLabel(item.takeId, item.name);
    const places: { channel: string; layer: number }[] = [];
    for (const [ch, c] of Object.entries(store.playout?.channels ?? {})) {
      for (const e of c.onAir) if (e.itemId === id) places.push({ channel: channelName(ch, store), layer: e.layer });
    }
    if (places.length > 0) {
      const r = await openDialog({
        title: W.DELETE_TITLE(label),
        body: [W.DELETE_ON_AIR_BODY(item.name, onAirPlaces(places), item.takeId)],
        buttons: [
          { id: 'cancel', label: S.BUTTON_CANCEL, isDefault: true },
          { id: 'delete', label: W.DELETE_KEEP_ON_AIR },
        ],
        cancelId: 'cancel',
      });
      if (r.button !== 'delete') return;
    }
    const change = await edit({ op: 'delete', itemIds: [id] });
    if (change && places.length === 0) toast(W.DELETED(label));
  }

  async function toggleGroup(g: GroupRow) {
    if (!g.collapsed && oncollapse?.(g.id)) return;
    await edit({ op: 'collapseGroup', groupId: g.id, collapsed: !g.collapsed });
  }

  async function renameGroup(g: GroupRow) {
    const r = await openDialog({
      title: W.RENAME_GROUP_TITLE,
      input: { label: W.RENAME_GROUP_LABEL, value: g.name },
      buttons: [
        { id: 'cancel', label: S.BUTTON_CANCEL },
        { id: 'rename', label: W.RENAME_BUTTON, isDefault: true },
      ],
      cancelId: 'cancel',
    });
    const name = r.value?.trim();
    if (r.button !== 'rename' || !name || name === g.name) return;
    await edit({ op: 'renameGroup', groupId: g.id, name });
  }

  async function deleteGroup(g: GroupRow) {
    const change = await edit({ op: 'deleteGroup', groupId: g.id });
    if (change) toast(W.GROUP_DELETED(g.name, g.count));
  }

  function openMenu(kind: 'item' | 'group', id: string, x: number, y: number) {
    menu = { kind, id, x, y };
  }

  function pick(action: string) {
    const m = menu;
    menu = null;
    if (!m) return;
    if (m.kind === 'item') {
      const item = itemOf(m.id);
      if (!item) return;
      switch (action) {
        case 'rename':
          return startEdit(m.id, 'name');
        case 'takeId':
          return startEdit(m.id, 'takeId');
        case 'target':
          return ontarget(item);
        case 'duplicate':
          return void duplicate(m.id);
        case 'delete':
          return void remove(m.id);
      }
    } else {
      const g = rows.find((r): r is GroupRow => r.kind === 'group' && r.id === m.id);
      if (!g) return;
      switch (action) {
        case 'renameGroup':
          return void renameGroup(g);
        case 'deleteGroup':
          return void deleteGroup(g);
        case 'renumber':
          return onrenumber({ group: g.id });
      }
    }
  }

  function groupMenuButton(e: MouseEvent, g: GroupRow) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu('group', g.id, r.left, r.bottom + 2);
  }

  /** Ctrl+D duplicate, Ctrl+Z undo, Ctrl+Shift+Z / Ctrl+Y redo, while no field has focus. */
  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.repeat || modalOpen() || isFieldElement(e.target as Element) || !(e.ctrlKey || e.metaKey) || e.altKey) return;
    const code = e.code;
    if (code === 'KeyD' && !e.shiftKey && selectedId) {
      e.preventDefault();
      void duplicate(selectedId);
    } else if (code === 'KeyZ') {
      e.preventDefault();
      if (e.shiftKey || !undoUnlink(selectedId)) void (e.shiftKey ? redo() : undo());
    } else if (code === 'KeyY' && !e.shiftKey) {
      e.preventDefault();
      void redo();
    }
  }

  // ---- drag to reorder (ADR-B: indicator only; the list moves on the engine's answer) ----
  function dragStart(e: DragEvent, id: ItemId) {
    dragging = id;
    e.dataTransfer?.setData('text/plain', id);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
  }

  function dragOver(e: DragEvent, id: ItemId) {
    if (!dragging) return;
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    dropMark = markFor(id, e.clientY, r.top, r.height);
  }

  function dragOverGroup(e: DragEvent, g: GroupRow) {
    if (!dragging) return;
    const first = itemRows.find((r) => r.groupId === g.id);
    if (!first) return;
    e.preventDefault();
    dropMark = { rowId: first.id, where: 'before' };
  }

  async function drop(e: DragEvent) {
    e.preventDefault();
    const id = dragging;
    const mark = dropMark;
    dragEnd();
    if (!id || !mark) return;
    const move = moveFor(rows, id, mark);
    if (move) await edit(move);
  }

  function dragEnd() {
    dragging = null;
    dropMark = null;
  }
</script>

<!-- Editing shortcuts only; transport remains the shell's single capturing listener. -->
<svelte:window onkeydown={onKeydown} />
<div class="rundown" data-testid="rundown">
  <div class="head">
    <span class="label">{W.RUNDOWN}</span>
    <button type="button" class="add" data-testid="rundown-add" onclick={onadd}>{W.ADD}</button>
  </div>
  <div class="cols">
    <span class="label small id">{W.COL_ID}</span>
    <span class="label small">{W.COL_ITEM}</span>
  </div>

  {#if empty}
    <div class="empty" data-testid="rundown-empty">
      <p class="title">{W.EMPTY_TITLE}</p>
      <button type="button" class="primary" onclick={onimport}>{W.EMPTY_IMPORT}</button>
      <button type="button" onclick={onadd}>{W.EMPTY_ADD}</button>
    </div>
  {:else}
    <div class="list" role="listbox" aria-label={W.RUNDOWN} tabindex="0" bind:this={panel}>
      {#each rows as row (row.kind + ':' + row.id)}
        {#if row.kind === 'group'}
          <div
            class="group"
            class:drop={dropMark !== null && itemRows.find((r) => r.groupId === row.id)?.id === dropMark.rowId && dropMark.where === 'before'}
            role="button"
            tabindex="-1"
            data-testid="rundown-group"
            data-group-id={row.id}
            onclick={() => toggleGroup(row)}
            onkeydown={(e) => { if (e.key === 'Enter') void toggleGroup(row); }}
            oncontextmenu={(e) => { e.preventDefault(); openMenu('group', row.id, e.clientX, e.clientY); }}
            ondragover={(e) => dragOverGroup(e, row)}
            ondrop={drop}
          >
            <span class="caret">{row.collapsed ? '▸' : '▾'}</span>
            <span class="gname">{row.name}</span>
            {#if row.collapsed}<span class="gcount">· {W.GROUP_COUNT(row.count)}</span>{/if}
            <button type="button" class="quiet more" aria-label={W.ROW_MENU} data-testid="group-menu" onclick={(e) => groupMenuButton(e, row)}>⋯</button>
          </div>
        {:else}
          {#key editing?.id === row.id ? editKey : 0}
            <RundownRow
              {row}
              editing={editing?.id === row.id ? editing.field : null}
              editValue={editing?.id === row.id ? editing.value : null}
              conflict={editing?.id === row.id ? conflict : null}
              dropMark={dropMark?.rowId === row.id ? dropMark.where : null}
              onselect={() => void sendTransport((dispatched) => cueItem(row.id, dispatched))}
              onmenu={(x, y) => openMenu('item', row.id, x, y)}
              oneditTakeId={() => startEdit(row.id, 'takeId')}
              oncommitName={(name) => void commitName(row.id, name)}
              oncommitTakeId={(text) => void commitTakeId(row.id, text)}
              oncanceledit={stopEdit}
              onuseNextFree={(n) => void useNextFree(row.id, n)}
              onswap={(holder) => void swap(row.id, holder)}
              ondragstart={(e) => dragStart(e, row.id)}
              ondragover={(e) => dragOver(e, row.id)}
              ondrop={drop}
              ondragend={dragEnd}
            />
          {/key}
        {/if}
      {/each}
    </div>
  {/if}

  {#if menu}
    <Menu items={menu.kind === 'item' ? itemMenu : groupMenu} x={menu.x} y={menu.y} onpick={pick} onclose={() => (menu = null)} />
  {/if}
</div>

<style>
  .rundown {
    display: flex;
    flex-direction: column;
    width: var(--rundown-width);
    flex: none;
    min-height: 0;
    background: var(--surface-1);
    border-right: 1px solid var(--border);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 48px;
    padding: 0 var(--space-4);
  }
  .add {
    font-weight: 600;
  }
  .cols {
    display: flex;
    gap: var(--space-2);
    padding: 0 var(--space-4) 6px 15px;
  }
  .label.small {
    font-size: var(--size-label-small);
  }
  .cols .id {
    width: 42px;
    text-align: right;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
  }
  .list:focus-visible {
    box-shadow: inset 0 0 0 2px var(--focus);
  }
  .group {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 var(--space-2) 0 var(--space-4);
    font-size: var(--size-label);
    font-weight: 600;
    letter-spacing: var(--tracking-label);
    text-transform: uppercase;
    color: var(--text-3);
    cursor: default;
    user-select: none;
  }
  .group:hover {
    background: var(--surface-3);
  }
  .group.drop::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 2px;
    background: var(--focus);
  }
  .caret {
    width: 10px;
    font-size: 10px;
  }
  .gcount {
    font-weight: 400;
    letter-spacing: 0;
    text-transform: none;
  }
  .group .more {
    margin-left: auto;
    width: 24px;
    height: 24px;
    padding: 0;
    color: var(--text-3);
    opacity: 0;
  }
  .group:hover .more {
    opacity: 1;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: 48px var(--space-4);
    text-align: center;
  }
  .empty .title {
    margin: 0 0 var(--space-2);
    font-weight: 600;
    color: var(--text);
  }
  .empty button {
    min-width: 200px;
    height: var(--input-height);
  }
</style>
