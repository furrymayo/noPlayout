<script lang="ts">
  import { untrack } from 'svelte';
  import { putHiddenActions } from '../../../lib/api.ts';
  import { applyChange } from '../../../lib/store.svelte.ts';
  import { readPreference, writePreference } from '../../../lib/local-prefs.ts';
  import type { OgrafAction, RundownItem } from '../../../lib/types.ts';
  import { variablesW as W } from '../../../wording/variables.ts';
  import Modal from '../../Modal.svelte';
  import { reportLinkError } from './model.ts';
  let { item, actions, enabled, onshow }: { item: RundownItem; actions: OgrafAction[]; enabled: boolean; onshow: (action: OgrafAction) => void } = $props();
  let info = $state(false), choosing = $state(false), expanded = $state(false), checked = $state<string[]>([]);
  let forItem = '';
  const hidden = $derived(actions.filter(a => item.hiddenActions.includes(a.id)));
  $effect(() => {
    const id = item.id, linked = Object.keys(item.links).length > 0;
    untrack(() => {
      if (id !== forItem) { info = false; choosing = false; expanded = false; forItem = id; }
      if (linked && actions.length && !readPreference(`first-link.${id}`)) {
        writePreference(`first-link.${id}`, true); info = hidden.length === 0;
      }
    });
  });
  async function save(ids: string[]) {
    try { applyChange((await putHiddenActions(item.id, { actionIds: ids })).body); choosing = false; info = false; }
    catch (e) { reportLinkError(e); }
  }
</script>
{#if info}<div class="info" data-testid="first-link-info"><b>{W.OWN_ACTIONS(item.name)}</b><p>{W.OWN_HELP}</p><button onclick={() => { checked = []; choosing = true; }}>{W.CHOOSE}</button><button onclick={() => info = false}>{W.NOT_NOW}</button></div>{/if}
{#if hidden.length}
  <button class="disclosure" onclick={() => expanded = !expanded}>{expanded ? '▾' : '▸'} {W.HIDDEN(hidden.length, hidden.map(a => a.name).join(', '))}</button>
  {#if expanded}<div class="hidden">{#each hidden as a (a.id)}<div><button disabled={!enabled} onclick={() => onshow(a)}>{a.name}</button><button onclick={() => save(item.hiddenActions.filter(id => id !== a.id))}>{W.UNHIDE}</button></div>{/each}</div>{/if}
{/if}
{#if choosing}<Modal title={W.HIDE_TITLE(`${item.takeId} ${item.name}`)} onclose={() => choosing = false} onenter={() => { if (checked.length) void save(checked); }}>
  <div class="choices">{#each actions as a (a.id)}<label><input type="checkbox" value={a.id} bind:group={checked} />{a.name}</label>{/each}</div>
  {#snippet buttons()}<button onclick={() => choosing = false}>{W.CANCEL}</button><button class="primary" disabled={!checked.length} onclick={() => save(checked)}>{W.HIDE(checked.length)}</button>{/snippet}
</Modal>{/if}
<style>
  .info { border:1px solid var(--focus); padding:12px; border-radius:8px; margin:8px 0; font-size:13px; } p { color:var(--text-2); } .disclosure { margin-top:12px; background:none; border:0; color:var(--text-3); height:auto; text-align:left; } .choices { display:grid; gap:12px; } .choices input { accent-color:var(--focus); } .hidden { display:flex; flex-wrap:wrap; gap:12px; padding:12px; }
</style>
