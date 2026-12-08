<script lang="ts">
  import { untrack } from 'svelte';
  import { holdModal } from '../../lib/ui.svelte.ts';
  import { variables } from '../../lib/variables.svelte.ts';
  import { readPreference, writePreference } from '../../lib/local-prefs.ts';
  import { navigate } from '../../shell/router.ts';
  import { variablesW as W } from '../../wording/variables.ts';
  import VariableRow from './VariableRow.svelte';
  const shown = $derived(variables.items.filter(v => v.inPlayout));
  let collapsed = $state(readPreference('variables-collapsed') ?? (typeof window !== 'undefined' && window.innerWidth < 1440));
  let menu = $state(false);
  $effect(() => { if (menu) return untrack(() => holdModal(() => menu = false)); });
  function collapse(value: boolean) { collapsed = value; menu = false; writePreference('variables-collapsed', value); }
  function manage() { navigate({ screen: 'datasources' }); }
</script>
{#if shown.length}
  {#if collapsed}
    <button class="rail" data-testid="variables-rail" onclick={() => collapse(false)}>◂ {W.TITLE} · {variables.items.length}</button>
  {:else}
    <section class="panel" data-testid="variables-panel">
      <header><b class="label">{W.HEADER}</b><span>{W.SOURCE} · {W.PANEL_SUB}</span><button aria-label={W.MANAGE} onclick={() => menu = !menu}>⋯</button><button aria-label={W.COLLAPSE} onclick={() => collapse(true)}>▸</button></header>
      {#if menu}<div class="menu"><button onclick={manage}>{W.MANAGE}</button><button onclick={manage}>{W.CHOOSE_PANEL}</button><button onclick={() => collapse(true)}>{W.COLLAPSE}</button></div>{/if}
      <div class="rows">{#each shown as v (v.id)}<VariableRow variable={v} />{/each}</div>
    </section>
  {/if}
{/if}
<style>
  .panel { width:572px; max-width:52%; flex:none; min-height:0; border:1px solid var(--border); border-radius:8px; background:var(--surface-1); position:relative; display:flex; flex-direction:column; }
  header { display:flex; align-items:center; gap:8px; padding:10px 12px; border-bottom:1px solid var(--border); }
  header span { font-size:12px; color:var(--text-3); flex:1; } header button { border:0; background:none; padding:0 4px; }
  .rows { overflow:auto; min-height:0; padding:0 12px; }
  .rail { width:44px; flex:none; writing-mode:vertical-rl; text-transform:uppercase; font-weight:600; letter-spacing:.07em; height:100%; }
  .menu { position:absolute; right:12px; top:44px; z-index:20; display:grid; padding:8px; background:var(--surface-2); border:1px solid var(--border-strong); }
  .menu button { text-align:left; border:0; }
</style>
