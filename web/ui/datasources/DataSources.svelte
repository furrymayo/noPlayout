<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { toastVariableError } from '../lib/variable-errors.ts';
  import * as api from '../lib/api.ts';
  import { FIELD_CANCEL, FIELD_COMMIT } from '../lib/field-keys.ts';
  import { copyText, lanAddresses } from '../lib/app.ts';
  import { applyChange, store } from '../lib/store.svelte.ts';
  import { holdModal, openDialog, toast } from '../lib/ui.svelte.ts';
  import { popup } from '../playout/data/link/popup.ts';
  import { serverNowUs, variables } from '../lib/variables.svelte.ts';
  import { clockDisplay } from '../lib/variable-format.ts';
  import { resetLabel } from '../lib/variable-labels.ts';
  import type { VariableView } from '../lib/types.ts';
  import { datasourcesW as W } from '../wording/datasources.ts';
  import { variablesW as V } from '../wording/variables.ts';
  import { settings as S } from '../wording/settings.ts';
  import Page from '../shell/Page.svelte';
  import VariableRow from '../playout/variables/VariableRow.svelte';
  import { labelOf } from '../playout/data/schema-form/model.ts';
  import { load, manifestState } from '../playout/data/manifests.svelte.ts';
  import { variableRequests } from '../settings/variable-requests.ts';
  import { apiAddress } from '../settings/remote.ts';
  let lan = $state<string[]>([]);
  onMount(() => { void lanAddresses().then(value => lan = value); });
  const address = $derived(apiAddress(lan, store.settings.document?.server.port ?? store.engine.port ?? 8686));
  import { deleteUndoToast } from '../playout/data/link/notices.svelte.ts';
  import VariableDialog from './VariableDialog.svelte';
  import { draftOf, copyName } from './model.ts';
  let dialog = $state<VariableView | 'new' | null>(null), menu = $state<string | null>(null), rename = $state<string | null>(null), name = $state('');
  let linksOnly = $state<string | null>(null), copying = $state(false);
  $effect(() => { if (menu) return untrack(() => holdModal(() => menu = null)); });
  $effect(() => {
    void store.generation;
    const ids = new Set(store.document?.items.filter(i => Object.keys(i.links).length).map(i => i.graphic.id));
    untrack(() => { for (const id of ids) void load(id); });
  });
  function fields(v: VariableView) {
    return (store.document?.items ?? []).flatMap(item => Object.entries(item.links).filter(([, l]) => l.variableId === v.id).map(([key, link]) => {
      const m = manifestState(item.graphic.id);
      const props = m?.state === 'ready' ? m.manifest.schema?.properties as Record<string, Record<string, unknown>> | undefined : undefined;
      return { item, key, link, label: V.FIELD_LABEL(item.takeId, item.name, labelOf(key, props?.[key] ?? {})) };
    }));
  }
  function report(e: unknown, name?: string) { if (name && toastVariableError(e, name)) return; if (e instanceof api.ApiError && e.kind !== 'busy' && e.kind !== 'stale') toast(e.title, { tone: 'error' }); }
  async function renameSave(v: VariableView) {
    if (rename !== v.id) return;
    const next = name; rename = null;
    try { await api.updateVariable(v.remoteName, { name: next }); } catch (e) { report(e, v.name); }
  }
  function renameKeys(node: HTMLInputElement, v: VariableView) {
    const commit = () => void renameSave(v), cancel = () => rename = null;
    node.addEventListener(FIELD_COMMIT, commit); node.addEventListener(FIELD_CANCEL, cancel);
    queueMicrotask(() => { node.focus(); node.select(); });
    return { destroy() { node.removeEventListener(FIELD_COMMIT, commit); node.removeEventListener(FIELD_CANCEL, cancel); } };
  }
  async function duplicate(v: VariableView) {
    menu = null;
    const draft = draftOf(v, serverNowUs()); delete draft.id; delete draft.remoteName;
    draft.name = copyName(v.name, variables.items.map(v => v.name));
    try { await api.createVariable(draft); } catch (e) { report(e, draft.name); }
  }
  async function remove(v: VariableView) {
    menu = null; const linked = fields(v);
    const result = await openDialog({ title: W.DELETE_TITLE(v.name), body: [W.DELETE_BODY(linked.length, v.display, linked.map(f => f.label).join(', '), v.name)], buttons: [{ id: 'cancel', label: W.CANCEL, isDefault: true }, { id: 'delete', label: W.DELETE_BUTTON }], cancelId: 'cancel' });
    if (result.button !== 'delete') return;
    const draft = draftOf(v, serverNowUs()), generation = store.generation, show = store.document?.id;
    try {
      await api.deleteVariable(v.remoteName);
      deleteUndoToast(v.id, W.DELETED_FIELDS(v.name, linked.map(f => f.label)), { label: V.UNDO, run: () => void (async () => {
        if (generation !== store.generation || show !== store.document?.id) return;
        try { await api.createVariable(draft); for (const f of linked) applyChange((await api.putItemLink(f.item.id, f.key, f.link)).body); }
        catch (e) { report(e, v.name); }
      })() });
    } catch (e) { report(e, v.name); }
  }
  async function reset() {
    const transitions = variables.items.map(v => `${v.name} ${v.display} → ${v.type === 'clock' ? clockDisplay(v.resetValuesMs[0]!, v.direction, v.tenthsUnderMinute) : v.start}`).join(', ');
    const result = await openDialog({ title: W.RESET_TITLE, body: [W.RESET_BODY, transitions, W.RESET_FOLLOW], buttons: [{ id: 'cancel', label: W.CANCEL, isDefault: true }, { id: 'reset', label: W.RESET_BUTTON(variables.items.length) }], cancelId: 'cancel' });
    if (result.button === 'reset') try { await api.resetAllVariables(); } catch (e) { report(e); }
  }
  function settings(v: VariableView) {
    if (v.type === 'number') return W.NUMBER_SETTINGS(v.min, v.max, String(v.start));
    if (v.type === 'text') return W.QUICK_SETTINGS(v.quickValues.length, v.start);
    if (v.type === 'yesNo') return W.START_SETTINGS(v.start ? V.YES : V.NO);
    return `${v.direction === 'up' ? W.UP : W.CLOCK_SETTINGS(resetLabel(v.resetValuesMs[0]!))}${v.follows ? ` · ${W.FOLLOWS.toLowerCase()} ${variables.byId.get(v.follows)?.name ?? ''}` : ''}`;
  }
  function inPlayout(v: VariableView, e: Event) {
    const target = e.currentTarget as HTMLInputElement, next = target.checked;
    target.checked = v.inPlayout;
    void api.updateVariable(v.remoteName, { inPlayout: next }).catch(e => report(e, v.name));
  }
  async function copy(text: string) { if (!(await copyText(text))) toast(S.COPY_FAILED, { tone: 'error' }); }
</script>
<Page title={W.TITLE}>
  <div class="layout">
    <aside><b>{W.SOURCE}</b><p>{W.BUILT_IN(variables.items.length)}</p><small>{W.STORAGE}</small></aside>
    <section><header><div><h2>{W.SOURCE}</h2><p>{W.HELP}</p></div><button onclick={reset}>{W.RESET}</button><button class="primary" onclick={() => dialog = 'new'}>{W.NEW}</button></header>
      <div class="scroll"><table><thead><tr>{#each W.COLUMNS as c}<th>{c}</th>{/each}<th>⋯</th></tr></thead><tbody>
        {#each variables.items.filter(v => !linksOnly || v.id === linksOnly) as v (v.id)}
          <tr data-variable-row={v.remoteName}><td>{#if rename === v.id}<input aria-label={W.RENAME} use:renameKeys={v} bind:value={name} onkeydown={(e) => { if (e.key === 'Enter') void renameSave(v); if (e.key === 'Escape') rename = null; }} onblur={() => renameSave(v)} />{:else}<b>{v.name}</b>{#if v.subLabel}<small>{v.subLabel}</small>{/if}{/if}</td><td>{V.TYPES[v.type]}</td>
          <td colspan="2" class="row-cell"><VariableRow variable={v} full /></td><td>{settings(v)}</td><td>{#if fields(v).length}{#each fields(v).slice(0, linksOnly ? undefined : 3) as f}<div>{f.label}</div>{/each}{#if fields(v).length > 3 && !linksOnly}<button onclick={() => linksOnly = v.id}>+{fields(v).length - 3}</button>{/if}{:else}<small>{W.NOT_LINKED}</small>{/if}</td>
          <td><input type="checkbox" aria-label={`${v.name} · ${W.COLUMNS[6]}`} checked={v.inPlayout} onchange={(e) => inPlayout(v, e)} /></td>
          <td class="menu-cell"><button aria-label={`${v.name} ⋯`} onclick={() => { menu = menu === v.id ? null : v.id; copying = false; }}>⋯</button>
            {#if menu === v.id}<div class="menu" use:popup={() => menu = null}><b>{v.name}</b><button onclick={() => { dialog = v; menu = null; }}>{W.EDIT}</button><button onclick={() => { rename = v.id; name = v.name; menu = null; }}>{W.RENAME}</button><button onclick={() => duplicate(v)}>{W.DUPLICATE}</button><button onclick={() => copying = !copying}>{W.COPY}</button>{#if copying}{#each variableRequests(address, v) as r}<button onclick={() => copy(r.copy)}>{r.does}</button>{/each}{/if}<button onclick={() => { linksOnly = v.id; menu = null; }}>{W.LINKS}</button><button class="danger" onclick={() => remove(v)}>{W.DELETE}</button></div>{/if}
          </td></tr>
        {/each}
      </tbody></table></div>
      {#if linksOnly}<button onclick={() => linksOnly = null}>{V.BACK}</button>{/if}
    </section>
  </div>
</Page>
{#if dialog}<VariableDialog variable={dialog === 'new' ? null : dialog} onclose={() => dialog = null} />{/if}
<style>
  .layout { display:flex; gap:24px; height:100%; } aside { width:210px; flex:none; padding:20px 12px; border-right:1px solid var(--border); } aside small { display:block; margin-top:45vh; } small,p { color:var(--text-3); font-size:13px; } section { flex:1; min-width:0; } header { display:flex; align-items:center; gap:12px; } header div { flex:1; } h2 { margin:12px 0 4px; font-size:24px; } .scroll { overflow:auto; padding-bottom:140px; } table { width:100%; border-collapse:collapse; } th { text-align:left; text-transform:uppercase; color:var(--text-3); font-size:11px; padding:12px 8px; } td { padding:8px; border-top:1px solid var(--border); font-size:13px; } td small { display:block; } .row-cell { min-width:330px; } .row-cell :global(.name) { display:none; } .row-cell :global(.row) { border:0; min-height:58px; } .menu-cell { position:relative; } .menu { display:grid; position:absolute; right:0; top:38px; z-index:20; width:240px; background:var(--surface-2); border:1px solid var(--border-strong); padding:8px; } .menu button { text-align:left; border:0; } .danger { color:var(--error); } input[type=checkbox] { accent-color:var(--focus); }
</style>
