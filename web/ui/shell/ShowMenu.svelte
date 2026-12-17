<script lang="ts">
  // The show menu (UI.md §0.2; m4-wording Q4): "Show <name> ▾" → New show…, Open show ▸ (every
  // show in the shows folder A→Z, ✓ on the open one; newest first once `modifiedUtcMs`
  // exists, GAP-E7), Save as…, Renumber… (U1 registers the dialog; hidden until it does).
  import { ApiError, call } from '../lib/api.ts';
  import { shellActions } from '../lib/actions.svelte.ts';
  import { resetTransport, sendTransport } from '../playout/actions.ts';
  import { channelName, store } from '../lib/store.svelte.ts';
  import type { ShowInfo, ShowSummary, ShowsList } from '../lib/types.ts';
  import { openDialog, toast } from '../lib/ui.svelte.ts';
  import { shell as W } from '../wording/shell.ts';
  import { sortShows } from './shows.ts';
  import { checkAllWebImages, webImageCount } from '../lib/media.svelte.ts';
  import { mediaW as MW } from '../wording/media.ts';

  let open = $state(false);
  let shows = $state<ShowSummary[]>([]);
  const current = $derived(store.playout?.show ?? null);
  const name = $derived(current?.name ?? W.UNTITLED_SHOW);
  const others = $derived(sortShows(shows));

  async function toggle() {
    open = !open;
    if (open) {
      try {
        const r = await call<ShowsList>('showsList');
        shows = r.body.shows;
      } catch {
        shows = [];
      }
    }
  }

  function onAirCount(): number {
    const channels = Object.values(store.playout?.channels ?? {});
    return channels.reduce((n, c) => n + c.onAir.length, 0);
  }

  /** CLEAR_BEFORE_OPEN: the engine's text, the count line, then clear all and retry. */
  async function withClear(e: ApiError, verb: string, retry: () => Promise<void>) {
    const onAir = onAirCount();
    const names = Object.entries(store.playout?.channels ?? {})
      .filter(([, c]) => c.onAir.length > 0)
      .map(([id]) => channelName(id));
    const line = W.ON_AIR_COUNT(onAir, names);
    const r = await openDialog({
      title: W.ON_AIR_TITLE,
      body: [e.title, line],
      buttons: [
        { id: 'cancel', label: W.BUTTON_CANCEL, isDefault: true },
        { id: 'clear', label: verb },
      ],
      cancelId: 'cancel',
    });
    if (r.button !== 'clear') return;
    resetTransport('preempt');
    // Use the same emergency chain as keys/clicks, but preserve this caller's
    // error dialog and do not open a show before CLEAR ALL actually answers.
    const cleared = await sendTransport(async (onDispatched) => {
      try {
        await call('rundownClearAll', { onDispatched });
        return { ok: true as const };
      } catch (error) {
        return { ok: false as const, error };
      }
    });
    if (!cleared) return;
    if (!cleared.ok) throw cleared.error;
    await retry();
  }

  async function openShow(s: ShowSummary) {
    open = false;
    const run = async () => {
      await call<ShowInfo>('showsOpen', { params: { showId: s.id } });
    };
    try {
      await run();
    } catch (e) {
      if (e instanceof ApiError && e.kind === 'conflict' && onAirCount() > 0) {
        await withClear(e, W.ON_AIR_BUTTON_OPEN, run).catch((err) => failed(err, s.name));
      } else {
        failed(e, s.name);
      }
    }
  }

  function failed(e: unknown, show: string) {
    const title = e instanceof ApiError ? e.title : String(e);
    void openDialog({
      title: W.OPEN_FAILED_TITLE(show),
      body: [title],
      footer: W.OPEN_FAILED_FOOTER(name),
      buttons: [{ id: 'ok', label: W.BUTTON_OK, isDefault: true }],
    });
  }

  async function newShow() {
    open = false;
    const r = await openDialog({
      title: W.NEW_SHOW_TITLE,
      input: { label: W.NEW_SHOW_NAME_LABEL, value: W.UNTITLED_SHOW },
      buttons: [
        { id: 'cancel', label: W.BUTTON_CANCEL },
        { id: 'create', label: W.NEW_SHOW_BUTTON, isDefault: true },
      ],
      cancelId: 'cancel',
    });
    if (r.button !== 'create') return;
    const run = async () => {
      await call<ShowInfo>('showsNew', { body: { name: r.value ?? W.UNTITLED_SHOW } });
    };
    try {
      await run();
    } catch (e) {
      if (e instanceof ApiError && e.kind === 'conflict' && onAirCount() > 0) {
        await withClear(e, W.ON_AIR_BUTTON_NEW, run).catch((err) => toast(String(err instanceof ApiError ? err.title : err), { tone: 'error' }));
      } else {
        toast(e instanceof ApiError ? e.title : String(e), { tone: 'error' });
      }
    }
  }

  async function saveAs() {
    open = false;
    const r = await openDialog({
      title: W.SAVE_AS_TITLE,
      input: { label: W.NEW_SHOW_NAME_LABEL, value: name },
      buttons: [
        { id: 'cancel', label: W.BUTTON_CANCEL },
        { id: 'save', label: W.SAVE_AS_BUTTON, isDefault: true },
      ],
      cancelId: 'cancel',
    });
    if (r.button !== 'save') return;
    try {
      await call<ShowInfo>('showsSaveAs', { body: { name: r.value ?? name } });
    } catch (e) {
      toast(e instanceof ApiError ? e.title : String(e), { tone: 'error' });
    }
  }

  function renumber() {
    open = false;
    shellActions.renumber?.();
  }
</script>

<div class="show">
  <button
    type="button"
    class="quiet show-button"
    aria-haspopup="menu"
    aria-expanded={open}
    data-testid="show-menu-button"
    onclick={toggle}
  >
    <span class="show-label">{W.SHOW_LABEL}</span>
    <span class="show-name">{name}</span>
    <span class="caret">▾</span>
  </button>
  {#if open}
    <div class="scrim-clear" onclick={() => (open = false)} aria-hidden="true"></div>
    <div class="menu" role="menu" data-testid="show-menu">
      <button type="button" role="menuitem" onclick={newShow}>{W.SHOW_MENU_NEW}</button>
      <div class="submenu">
        <div class="submenu-title">{W.SHOW_MENU_OPEN}</div>
        {#if others.length === 0}
          <div class="empty">{W.SHOW_MENU_NO_OTHER}</div>
        {:else}
          {#each others as s (s.id)}
            <button type="button" role="menuitem" class="show-row" onclick={() => openShow(s)}>
              <span class="check">{s.id === current?.id ? '✓' : ''}</span>
              <span>{s.name}</span>
            </button>
          {/each}
        {/if}
      </div>
      <button type="button" role="menuitem" onclick={saveAs}>{W.SHOW_MENU_SAVE_AS}</button>
      {#if shellActions.renumber}
        <button type="button" role="menuitem" onclick={renumber}>{W.SHOW_MENU_RENUMBER}</button>
      {/if}
      <button type="button" role="menuitem" disabled={webImageCount() === 0} title={webImageCount() === 0 ? MW.NO_IMAGES : undefined} onclick={() => { open = false; void checkAllWebImages(); }}>{MW.CHECK_ALL}</button>
    </div>
  {/if}
</div>

<style>
  .show {
    position: relative;
  }
  .show-button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--size-body);
  }
  .show-label {
    color: var(--text-2);
  }
  .show-name {
    font-weight: 600;
  }
  .caret {
    color: var(--text-3);
    font-size: 11px;
  }
  .scrim-clear {
    position: fixed;
    inset: 0;
  }
  .menu {
    position: absolute;
    left: 0;
    top: calc(100% + 4px);
    min-width: 240px;
    display: flex;
    flex-direction: column;
    padding: var(--space-1);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    z-index: 10;
  }
  .menu button {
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
  .submenu {
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    margin: var(--space-1) 0;
    padding: var(--space-1) 0;
    display: flex;
    flex-direction: column;
  }
  .submenu-title {
    padding: 4px var(--space-3);
    font-size: var(--size-small);
    color: var(--text-2);
  }
  .empty {
    padding: 4px var(--space-3) 4px 28px;
    font-size: var(--size-small);
    color: var(--text-3);
  }
  .show-row {
    display: flex;
    gap: var(--space-2);
  }
  .check {
    width: 12px;
    color: var(--text-2);
  }
</style>
