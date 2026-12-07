<script lang="ts">
  // The data panel (UI.md §2.2 "Data panel", §2.3, §2.5; rev 3 p.8/p.11, rev 4 p.6; m4-wording
  // Q1/Q2; ADR 0132, ADR-B): the selected item's data as a schema form. Title "12 L3 · #11
  // Carter [CUED] Not on air yet" / "[ON AIR] changes go live" / "[❄ Updates frozen]"; the
  // Live updates switch; the pending footer "2 changes not sent · [Update] [Discard]" (also
  // Ctrl+Enter); custom actions as buttons (disabled with one hint line until the item is on
  // air) with inline payload forms and a pin toggle each; ⋯ → "Reset to the graphic's
  // defaults"; the missing-graphic state. Typing echoes at once, `PATCH …/data` goes 100 ms
  // after the last keystroke per field, and a remote change to a focused field waits for blur.
  import { onDestroy, untrack } from 'svelte';
  import { ApiError, call } from '../../lib/api.ts';
  import { registerShellAction, shellActions } from '../../lib/actions.svelte.ts';
  import { applyChange, channelName, store } from '../../lib/store.svelte.ts';
  import type { ActionsResponse, Change, OgrafAction, RundownItem } from '../../lib/types.ts';
  import { openDialog, toast, ui } from '../../lib/ui.svelte.ts';
  import { data as W } from '../../wording/data.ts';
  import ActionForm from '../strip/ActionForm.svelte';
  import { actionName, hasPayload } from '../strip/strip.ts';
  import { panelFor, resetBody, resetNeedsConfirm, resetToast } from './data.ts';
  import { forget, manifestState } from './manifests.svelte.ts';
  import { type GddProperty, defaultsOf, fieldForPointer, fieldsOf, validate } from './schema-form/model.ts';
  import SchemaForm from './schema-form/SchemaForm.svelte';

  /** ADR-B: the PATCH goes this long after the last keystroke per field. */
  export const PATCH_DEBOUNCE_MS = 100;

  let { debounceMs = PATCH_DEBOUNCE_MS }: { debounceMs?: number } = $props();

  const model = $derived(panelFor(store.document, store.playout, (id) => channelName(id, store)));
  const manifest = $derived(model ? manifestState(model.item.graphic.id) : null);
  const schema = $derived(manifest?.state === 'ready' ? ((manifest.manifest.schema ?? null) as GddProperty | null) : null);
  const fields = $derived(fieldsOf(schema));
  const actions = $derived(manifest?.state === 'ready' ? (manifest.manifest.customActions ?? []) : []);

  // The local echo: `values` mirrors the item's data; a field with focus keeps its typed
  // value until blur (remote changes to it are held, ADR-B `focusedGuard`).
  let values = $state<Record<string, unknown>>({});
  let errors = $state<Record<string, string>>({});
  let itemId = $state<string | null>(null);
  let focused = $state<string | null>(null);
  let held: Record<string, unknown> | null = null;
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  const staged = new Set<string>();
  let previousData: Record<string, unknown> = {};
  let generation = -1;
  let alive = true;

  function cancelEdits() {
    for (const t of timers.values()) clearTimeout(t);
    timers.clear();
    staged.clear();
  }
  onDestroy(() => { alive = false; cancelEdits(); });

  $effect(() => {
    const engineGeneration = store.generation;
    const item = model?.item ?? null;
    const data = item ? structuredClone($state.snapshot(item.data)) as Record<string, unknown> : {};
    // Track authoritative data only, never the local echo or focus; otherwise reading and
    // replacing `values` retriggers this effect indefinitely as soon as a field has focus.
    untrack(() => {
      if ((item?.id ?? null) !== itemId || engineGeneration !== generation) {
        generation = engineGeneration;
        cancelEdits();
        itemId = item?.id ?? null;
        values = data;
        errors = {};
        held = null;
        focused = null;
        openAction = null;
        menuOpen = false;
      } else {
        const next = { ...data };
        for (const key of new Set([...Object.keys(values), ...Object.keys(data)])) {
          const changed = JSON.stringify(data[key]) !== JSON.stringify(previousData[key]);
          if (key === focused) {
            next[key] = values[key];
            if (changed) held = data;
          } else if (staged.has(key)) next[key] = values[key];
        }
        values = next;
      }
      previousData = data;
    });
  });

  function onFocusKey(key: string) {
    focused = key;
  }
  function onBlurKey(key: string) {
    if (focused === key) focused = null;
    if (held) {
      if (key in held) values[key] = held[key];
      else delete values[key];
      held = null;
    }
  }

  function onChange(key: string, value: unknown) {
    const item = model?.item;
    if (!item) return;
    const field = fields.find((f) => f.key === key);
    const t = timers.get(key);
    if (t) clearTimeout(t);
    timers.delete(key);
    const err = field ? validate(field, value) : null;
    staged.add(key);
    if (err) {
      errors[key] = err;
      return;
    }
    delete errors[key];
    timers.set(
      key,
      setTimeout(() => {
        timers.delete(key);
        void patch(item.id, key, value);
      }, debounceMs),
    );
  }

  async function patch(id: string, key: string, value: unknown): Promise<boolean> {
    try {
      const r = await call<Change>('itemPatchData', { params: { itemId: id }, body: { [key]: value === undefined ? null : value } });
      applyChange(r.body);
      if (itemId === id && !timers.has(key) && JSON.stringify(values[key]) === JSON.stringify(value)) staged.delete(key);
      return true;
    } catch (e) {
      if (e instanceof ApiError) {
        if (itemId !== id) return false;
        const fieldErr = e.errors.find((x) => fieldForPointer(x.path) === key);
        if (fieldErr) errors[key] = fieldErr.message;
        else if (e.kind !== 'busy') toast(e.title, { tone: 'error' });
      }
      return false;
    }
  }

  async function setLive(item: RundownItem, liveUpdate: boolean) {
    try {
      const r = await call<Change>('rundownEdit', { body: { op: 'setLiveUpdate', itemId: item.id, liveUpdate } });
      applyChange(r.body);
    } catch (e) {
      if (e instanceof ApiError && e.kind !== 'busy') toast(e.title, { tone: 'error' });
    }
  }

  let sendingPending = false;
  async function updateNow() {
    const item = model?.item;
    if (!item || sendingPending || Object.keys(errors).length || (!model?.pending.length && !timers.size)) return;
    const engineGeneration = store.generation;
    const current = () => alive && store.generation === engineGeneration && model?.item.id === item.id;
    sendingPending = true;
    try {
      // A shortcut during the 100 ms debounce must send the text on screen, not the old
      // server data. Await each PATCH before Update; a refused field never goes to air.
      const queued = [...timers.keys()].map((key) => [key, structuredClone($state.snapshot(values[key]))] as const);
      for (const [key] of queued) { clearTimeout(timers.get(key)); timers.delete(key); }
      for (const [key, value] of queued) {
        if (!current() || !await patch(item.id, key, value)) return;
      }
      if (!current()) return;
      await call<ActionsResponse>('itemUpdateNow', { params: { itemId: item.id } });
    } catch (e) {
      if (e instanceof ApiError && e.kind !== 'busy') toast(e.title, { tone: 'error' });
    } finally {
      sendingPending = false;
    }
  }

  async function discard() {
    const item = model?.item;
    if (!item) return;
    cancelEdits();
    errors = {};
    try {
      const r = await call<Change>('itemDiscardPending', { params: { itemId: item.id } });
      applyChange(r.body);
    } catch (e) {
      if (e instanceof ApiError && e.kind !== 'busy') toast(e.title, { tone: 'error' });
    }
  }

  $effect(() => registerShellAction('sendPending', () => void updateNow()));

  let menuOpen = $state(false);

  async function reset() {
    menuOpen = false;
    const m = model;
    if (!m || !schema) return;
    if (resetNeedsConfirm(m)) {
      const r = await openDialog({
        title: W.RESET_TITLE(m.item.name),
        body: [resetBody(m)],
        buttons: [
          { id: 'cancel', label: W.RESET_CANCEL, isDefault: true },
          { id: 'reset', label: W.RESET_CONFIRM },
        ],
        cancelId: 'cancel',
      });
      if (r.button !== 'reset') return;
    }
    try {
      const resp = await call<Change>('rundownEdit', { body: { op: 'setData', itemId: m.item.id, data: defaultsOf(schema) } });
      applyChange(resp.body);
      toast(resetToast(m));
    } catch (e) {
      if (e instanceof ApiError && e.kind !== 'busy') toast(e.title, { tone: 'error' });
    }
  }

  // Custom actions: inline payload form under the button; pin toggle per action.
  let openAction = $state<string | null>(null);

  async function runAction(a: OgrafAction, payload: Record<string, unknown>) {
    const item = model?.item;
    if (!item) return;
    try {
      await call('itemAction', { params: { itemId: item.id, actionId: a.id }, body: payload });
    } catch (e) {
      if (e instanceof ApiError && !e.errors.length && e.kind !== 'busy') toast(e.title, { tone: 'error' });
      throw e;
    }
  }

  function clickAction(a: OgrafAction) {
    if (!model?.actionsEnabled) return;
    if (hasPayload(a)) openAction = openAction === a.id ? null : a.id;
    else void runAction(a, {}).catch(() => {}); // runAction already reports the refusal.
  }

  async function togglePin(a: OgrafAction, pinned: boolean) {
    const item = model?.item;
    if (!item) return;
    const next = pinned ? [...item.pinnedActions.filter((x) => x !== a.id), a.id] : item.pinnedActions.filter((x) => x !== a.id);
    try {
      const r = await call<Change>('rundownEdit', { body: { op: 'setPinnedActions', itemId: item.id, actions: next } });
      applyChange(r.body);
    } catch (e) {
      if (e instanceof ApiError && e.kind !== 'busy') toast(e.title, { tone: 'error' });
    }
  }

  // Ctrl+Enter while typing in the panel sends the pending changes (UI.md §2.5); outside a
  // field the shell's hotkey layer resolves `sendPending` and U1's handler calls the action.
  let root = $state<HTMLElement | null>(null);
  $effect(() => {
    const onKeydown = (e: KeyboardEvent) => {
      if (!e.defaultPrevented && !e.repeat && !ui.dialogs.length && !document.querySelector('[role="dialog"]') && e.key === 'Enter' && e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && root && e.target instanceof Node && root.contains(e.target)) {
        e.preventDefault();
        void updateNow();
      }
    };
    window.addEventListener('keydown', onKeydown);
    return () => window.removeEventListener('keydown', onKeydown);
  });

  function retryManifest() {
    if (model) forget(model.item.graphic.id);
  }
</script>

<section class="panel" data-testid="data-panel" bind:this={root}>
  {#if !model}
    <div class="empty">{W.NOTHING_SELECTED}</div>
  {:else}
    <header class="ph">
      <span class="label">{W.LABEL}</span>
      <b class="title" data-testid="data-title"><span class="num">{model.title.takeId}</span> {model.title.name}</b>
      {#if model.title.chip === 'onAir'}
        <span class="chip pgm" data-testid="data-chip">{model.title.chipText}</span>
      {:else if model.title.chip === 'cued'}
        <span class="chip pvw" data-testid="data-chip">{model.title.chipText}</span>
      {/if}
      {#if model.title.frozen}<span class="chip frozen" data-testid="frozen-chip">{W.FROZEN_CHIP}</span>{/if}
      {#if model.title.sub}<span class="sub" data-testid="data-sub">{model.title.sub}</span>{/if}
      <span class="spacer"></span>
      <label class="live">
        <span>{W.LIVE_UPDATES}</span>
        <input type="checkbox" role="switch" class="switch" data-testid="live-updates" checked={model.item.liveUpdate} aria-checked={model.item.liveUpdate}
          onchange={(e) => void setLive(model.item, (e.target as HTMLInputElement).checked)} />
      </label>
      {#if schema}
        <span class="menu-wrap">
          <button type="button" class="quiet more" aria-label={W.MENU_LABEL} aria-haspopup="menu" aria-expanded={menuOpen} onclick={() => (menuOpen = !menuOpen)}>⋯</button>
          {#if menuOpen}
            <div class="scrim-clear" role="presentation" onclick={() => (menuOpen = false)}></div>
            <div class="menu" role="menu">
              <button type="button" role="menuitem" data-testid="reset-defaults" onclick={() => void reset()}>{W.MENU_RESET}</button>
            </div>
          {/if}
        </span>
      {/if}
    </header>

    <div class="body">
      {#if manifest?.state === 'missing'}
        <div class="missing" data-testid="graphic-missing">
          <div class="missing-title"><span class="light error">!</span> {W.MISSING}</div>
          <div class="missing-note">{W.MISSING_NOTE}</div>
          <div class="buttons">
            {#if shellActions.openLibraryPicker}
              <button type="button" onclick={() => shellActions.openLibraryPicker?.(model.item.id)}>{W.MISSING_FIND}</button>
            {/if}
            {#if shellActions.importPackage}
              <button type="button" onclick={() => { shellActions.importPackage?.(); retryManifest(); }}>{W.MISSING_IMPORT}</button>
            {/if}
          </div>
        </div>
      {:else if manifest?.state === 'failed'}
        <div class="missing-note">{manifest.title}</div>
      {:else if manifest?.state === 'ready'}
        {#if schema}<SchemaForm {fields} bind:values {errors} {onChange} {onFocusKey} {onBlurKey} />{/if}
        {#if actions.length}
          <div class="actions" data-testid="actions">
            <div class="label">{W.ACTIONS}</div>
            {#if model.actionsHint}<div class="hint" data-testid="actions-hint">{model.actionsHint}</div>{/if}
            <div class="action-row">
              {#each actions as a (a.id)}
                <div class="action">
                  <button type="button" disabled={!model.actionsEnabled} data-testid="action-{a.id}" onclick={() => clickAction(a)}
                    >{hasPayload(a) ? `${actionName(a)}…` : actionName(a)}</button
                  >
                  <label class="pin" title={W.PIN}>
                    <input type="checkbox" checked={model.item.pinnedActions.includes(a.id)} data-testid="pin-{a.id}"
                      onchange={(e) => void togglePin(a, (e.target as HTMLInputElement).checked)} />
                    <span>{W.PIN}</span>
                  </label>
                </div>
              {/each}
            </div>
            {#each actions as a (a.id)}
              {#if openAction === a.id && model.actionsEnabled}
                <ActionForm inline actionName={actionName(a)} label={`${model.item.takeId} ${model.item.name}`} schema={a.schema ?? null}
                  send={(payload) => runAction(a, payload)} onClose={() => (openAction = null)} />
              {/if}
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    {#if model.pendingText}
      <footer class="pending" data-testid="pending-footer">
        <span class="warn-text">{model.pendingText}</span>
        <span class="dot">·</span>
        <button type="button" onclick={() => void updateNow()} data-testid="update-now">{W.UPDATE} <kbd>{W.UPDATE_KEY}</kbd></button>
        <button type="button" onclick={() => void discard()} data-testid="discard">{W.DISCARD}</button>
      </footer>
    {/if}
  {/if}
</section>

<style>
  .panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }
  .empty {
    padding: var(--space-4);
    color: var(--text-3);
  }
  .ph {
    height: 46px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 16px;
    border-bottom: 1px solid var(--border);
  }
  .title {
    font-size: var(--size-body);
    font-weight: 700;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chip.pgm {
    background: var(--tally-program);
    color: var(--tally-program-ink);
  }
  .chip.pvw {
    background: var(--tally-preview);
    color: var(--tally-preview-ink);
  }
  .chip.frozen {
    border: 1px solid var(--warn);
    color: var(--warn);
    text-transform: none;
    letter-spacing: 0;
  }
  .sub {
    font-size: 14px;
    color: var(--text-2);
  }
  .spacer {
    flex: 1;
  }
  .live {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 14px;
    color: var(--text-2);
  }
  .switch {
    appearance: none;
    width: 38px;
    height: 22px;
    border-radius: 11px;
    background: var(--border-strong);
    border: none;
    position: relative;
    cursor: pointer;
    padding: 0;
  }
  .switch::after {
    content: '';
    position: absolute;
    left: 3px;
    top: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: left var(--transition);
  }
  .switch:checked {
    background: var(--focus);
  }
  .switch:checked::after {
    left: 19px;
  }
  .menu-wrap {
    position: relative;
  }
  .more {
    width: var(--control-height);
    padding: 0;
    color: var(--text-3);
    font-size: 18px;
  }
  .scrim-clear {
    position: fixed;
    inset: 0;
    z-index: 9;
  }
  .menu {
    position: absolute;
    right: 0;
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
    border: none;
    background: none;
    text-align: left;
    font-size: var(--size-body);
  }
  .menu button:hover {
    background: var(--surface-3);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 14px 16px 16px;
  }
  .actions {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .hint {
    margin: 6px 0 8px;
    font-size: var(--size-small);
    color: var(--text-3);
  }
  .action-row {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 18px;
    margin-top: 8px;
  }
  .action {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .pin {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-3);
  }
  .pin input {
    width: 14px;
    height: 14px;
    padding: 0;
    margin: 0;
  }
  .missing {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .missing-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
  }
  .missing-note {
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .buttons {
    display: flex;
    gap: 10px;
  }
  .pending {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-top: 1px solid var(--warn);
    background: var(--warn-tint);
    font-size: 14px;
  }
  .warn-text {
    color: var(--warn);
    font-weight: 600;
  }
  .dot {
    color: var(--text-3);
  }
  kbd {
    display: inline-block;
    padding: 0 5px;
    margin-left: 6px;
    border: 1px solid currentColor;
    border-radius: 4px;
    font: inherit;
    font-size: 11.5px;
    line-height: 17px;
    font-weight: 600;
    opacity: 0.75;
  }
</style>
