<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiError, call } from '../lib/api.ts';
  import { DEFAULT_BINDINGS, NUMPAD_LAYOUT, ALTERNATES, displayChord } from '../lib/hotkeys.ts';
  import { fetchRundown } from '../lib/session.svelte.ts';
  import { store } from '../lib/store.svelte.ts';
  import type { Edit, FieldError, HotkeyAction, Settings, TakeIdKey } from '../lib/types.ts';
  import { settings as W } from '../wording/settings.ts';
  import { errors as WE } from '../wording/errors.ts';
  import { ACTION_ROWS, captureChord, displayBinding, grabNote, takeIdKeyRows, withBinding } from './hotkeys-edit.ts';
  import { actionLabel, bindingConflict, defaultBindings, errorAt, isReserved } from './validate.ts';
  import { parseTakeId } from './remote.ts';
  let { doc, errors, onedit }: { doc: Settings; errors: FieldError[]; onedit: (doc: Settings) => void } = $props();
  let capture = $state<HotkeyAction | 'takeId' | null>(null);
  let captureError = $state<string | null>(null);
  let number = $state('10'); let does = $state<TakeIdKey['action']>('cue');
  let testing = $state(false); let last = $state<string | null>(null); let saving = $state(false);
  const rows = $derived(takeIdKeyRows(store.document?.takeIdKeys ?? [], store.document?.items ?? []));
  const note = grabNote(navigator.platform, navigator.userAgent);
  function hotkeys(p: Partial<Settings['hotkeys']>) { onedit({ ...doc, hotkeys: { ...doc.hotkeys, ...p } }); }
  async function editKey(edit: Edit) {
    if (saving) return; saving = true;
    try { await call('rundownEdit', { body: edit }); await fetchRundown(); capture = null; captureError = null; }
    catch (e) { captureError = e instanceof ApiError ? e.title : WE.ENGINE_NOT_ANSWERING; }
    finally { saving = false; }
  }
  function key(e: KeyboardEvent) {
    if (!capture && !testing) return;
    // Capture must include Esc (OUT's default); only the explicit Cancel button cancels.
    // This listener stops the shell from interpreting the very chord being captured/tested.
    e.preventDefault(); e.stopImmediatePropagation();
    const chord = captureChord(e); if (!chord || e.repeat) return;
    if (testing) { last = displayChord(chord); return; }
    if (capture === 'takeId') {
      const takeId = parseTakeId(number);
      if (takeId === null) { captureError = W.TRY_INVALID; return; }
      const used = Object.values(doc.hotkeys.bindings).some((c) => c.includes(chord)) || (doc.hotkeys.layout === 'numpad' && chord in NUMPAD_LAYOUT) || chord in ALTERNATES;
      if (isReserved(chord) || used || rows.some((r) => r.key === chord)) { captureError = W.TAKE_ID_KEY_CONFLICT; return; }
      void editKey({ op: 'putTakeIdKey', replace: null, binding: { key: chord, takeId, action: does } });
    } else if (capture) {
      captureError = bindingConflict(chord, capture, doc.hotkeys.bindings);
      if (!captureError && rows.some((r) => r.key === chord)) captureError = W.TAKE_ID_KEY_CONFLICT;
      if (!captureError) { hotkeys({ bindings: withBinding(doc.hotkeys.bindings, capture, chord) }); capture = null; }
    }
  }
  onMount(() => { window.addEventListener('keydown', key, true); return () => window.removeEventListener('keydown', key, true); });
</script>
<div class="fields">
  <table><thead><tr><th>{W.HOTKEYS_ACTION}</th><th>{W.HOTKEYS_KEY}</th><th>{W.HOTKEYS_ALSO_TYPING}</th><th></th></tr></thead><tbody>
    {#each ACTION_ROWS as row}<tr><td>{row.label}{#if row.sub}<div class="hint">{row.sub}</div>{/if}</td><td>{displayBinding(doc.hotkeys.bindings[row.action] ?? DEFAULT_BINDINGS[row.action]).join(' · ')}{#if errorAt(errors, `/hotkeys/bindings/${row.action}`)}<p class="error">{errorAt(errors, `/hotkeys/bindings/${row.action}`)}</p>{/if}</td><td>{row.typing}</td><td><button type="button" data-action={row.action} onclick={() => { capture = row.action; captureError = null; }}>{W.HOTKEYS_CHANGE}</button></td></tr>{/each}
    <tr><td>{W.ACTION_TAKE_ID_ENTRY}</td><td>{W.TAKE_ID_ENTRY_KEYS}</td><td>{W.TAKE_ID_ENTRY_TYPING}</td><td>{W.HOTKEYS_FIXED}</td></tr>
  </tbody></table>
  {#if capture}<div class="actions" role="status"><span>{capture === 'takeId' ? W.CAPTURE_TAKE_ID_KEY(parseTakeId(number) ?? 0) : W.CAPTURE_PROMPT(actionLabel(capture))}</span><button type="button" onclick={() => { capture = null; captureError = null; }}>{W.CAPTURE_CANCEL}</button></div>{/if}
  {#if captureError}<p class="error" role="alert">{captureError}</p>{/if}
  <label>{W.KEY_LAYOUT}<select value={doc.hotkeys.layout} onchange={(e) => hotkeys({ layout: e.currentTarget.value as Settings['hotkeys']['layout'] })}><option value="standard">{W.LAYOUT_STANDARD}</option><option value="numpad">{W.LAYOUT_NUMPAD}</option></select></label>
  {#if doc.hotkeys.layout === 'numpad'}<p class="hint">{W.LAYOUT_NUMPAD_NOTE}</p>{/if}
  {#if note}<p class="warn">▲ {note}</p>{/if}
  <label>{W.TEST_BOX_LABEL}<input readonly aria-label={W.TEST_BOX_LABEL} onfocus={() => testing = true} onblur={() => testing = false} /></label><p>{last ? W.TEST_BOX_LAST(last) : W.TEST_BOX_IDLE}</p><p class="hint">{W.TEST_BOX_NOTE}</p>
  <h3>{W.TAKE_ID_KEYS_TITLE}</h3><p class="hint">{W.TAKE_ID_KEYS_HELP}</p>
  {#if store.document}
    <table><thead><tr><th>{W.TAKE_ID_KEYS_KEY}</th><th>{W.TAKE_ID_KEYS_TAKE_ID}</th><th>{W.TAKE_ID_KEYS_ITEM}</th><th>{W.TAKE_ID_KEYS_DOES}</th><th></th></tr></thead><tbody>
      {#each rows as row}<tr><td>{row.display}</td><td><input type="number" min="1" max="9999" aria-label={W.TAKE_ID_KEYS_TAKE_ID} value={row.takeId} onchange={(e) => { const n = parseTakeId(e.currentTarget.value); if (n) void editKey({ op: 'putTakeIdKey', replace: row.key, binding: { key: row.key, takeId: n, action: row.action } }); }} /></td><td class:warn={!row.item}>{row.item ?? W.NO_ITEM(row.takeId)}</td><td><select value={row.action} aria-label={W.TAKE_ID_KEYS_DOES} onchange={(e) => editKey({ op: 'putTakeIdKey', replace: row.key, binding: { key: row.key, takeId: row.takeId, action: e.currentTarget.value as TakeIdKey['action'] } })}><option value="cue">{W.DOES_CUE}</option><option value="cueAndTake">{W.DOES_CUE_AND_TAKE}</option></select></td><td><button type="button" disabled={saving} onclick={() => editKey({ op: 'removeTakeIdKey', key: row.key })}>{W.REMOVE_KEY}</button></td></tr>{/each}
    </tbody></table>
    <div class="actions"><label>{W.TAKE_ID_KEYS_TAKE_ID}<input value={number} inputmode="numeric" oninput={(e) => number = e.currentTarget.value} /></label><select aria-label={W.TAKE_ID_KEYS_DOES} bind:value={does}><option value="cue">{W.DOES_CUE}</option><option value="cueAndTake">{W.DOES_CUE_AND_TAKE}</option></select><button type="button" disabled={saving || parseTakeId(number) === null} onclick={() => { capture = 'takeId'; captureError = null; }}>{W.ADD_TAKE_ID_KEY}</button></div>
  {:else}<p class="hint">{W.TAKE_ID_KEY_NO_SHOW}</p>{/if}
  <p class="hint">{W.TAKE_ID_KEYS_NOTE}</p>
  <button type="button" onclick={() => hotkeys({ bindings: defaultBindings(), layout: 'standard' })}>{W.RESET_DEFAULTS}</button>
</div>
