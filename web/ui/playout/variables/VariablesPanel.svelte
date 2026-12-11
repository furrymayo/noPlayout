<script lang="ts">
  import { untrack } from 'svelte';
  import { pageEnd } from './panel-model.ts';
  import { popup } from '../data/link/popup.ts';
  import { holdModal } from '../../lib/ui.svelte.ts';
  import { variables } from '../../lib/variables.svelte.ts';
  import { readPreference, writePreference } from '../../lib/local-prefs.ts';
  import { navigate } from '../../shell/router.ts';
  import { variablesW as W } from '../../wording/variables.ts';
  import VariableRow from './VariableRow.svelte';
  const shown = $derived(variables.items.filter(v => v.inPlayout));
  let first = $state(0), height = $state(300);
  const start = $derived(Math.min(first, Math.max(0, shown.length - 1)));
  const end = $derived(pageEnd(shown, start, Math.max(0, height - (start ? 28 : 0))));
  function viewport(node: HTMLElement) {
    // Measure the stable panel budget, not the rows after the above cue appears.
    // Subtract that cue synchronously in pageEnd so a scroll never paints a cut row.
    const panel = node.parentElement!;
    const measure = () => { height = panel.clientHeight - panel.querySelector('header')!.offsetHeight - 28; };
    const observer = new ResizeObserver(measure); observer.observe(panel);
    node.addEventListener('wheel', scrollRows, { passive:false });
    return { destroy() { observer.disconnect(); node.removeEventListener('wheel', scrollRows); } };
  }
  function scrollRows(e: WheelEvent) {
    if (!e.deltaY || (e.target as Element).closest('[role=dialog], [role=menu]')) return;
    e.preventDefault();
    first = Math.max(0, Math.min(shown.length - 1, start + (e.deltaY > 0 && end < shown.length ? 1 : e.deltaY < 0 ? -1 : 0)));
  }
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
      {#if menu}<div class="menu" use:popup={() => menu = false}><button onclick={manage}>{W.MANAGE}</button><button onclick={manage}>{W.CHOOSE_PANEL}</button><button onclick={() => collapse(true)}>{W.COLLAPSE}</button></div>{/if}
      <button class="cue above" class:absent={!start} disabled={!start} onclick={() => first = Math.max(0, start - Math.max(1, end - start))}>{W.ABOVE(start, shown.slice(0, start).map(v => v.name).join(', '))}</button>
      <div class="rows" use:viewport role="group" aria-label={W.TITLE}>{#each shown.slice(start, end) as v (v.id)}<VariableRow variable={v} />{/each}</div>
      <button class="cue below" class:absent={end >= shown.length} disabled={end >= shown.length} onclick={() => first = end}>{W.BELOW(shown.length - end, shown.slice(end).map(v => v.name).join(', '))}</button>
    </section>
  {/if}
{/if}
<style>
  .panel { width:572px; max-width:52%; flex:none; min-height:0; border:1px solid var(--border); border-radius:8px; background:var(--surface-1); position:relative; display:flex; flex-direction:column; }
  header { display:flex; align-items:center; gap:8px; padding:10px 12px; border-bottom:1px solid var(--border); }
  header span { font-size:12px; color:var(--text-3); flex:1; } header button { border:0; background:none; padding:0 4px; }
  .rows { flex:1; overflow:hidden; min-height:0; padding:0 12px; }
  .cue { display:block; flex:none; width:100%; height:28px; min-height:28px; text-align:left; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; border:0; border-radius:0; background:none; color:var(--text-3); font-size:12px; padding:0 12px; }
  .above.absent { visibility:hidden; height:0; min-height:0; }
  .below { margin-top:auto; } .below.absent { visibility:hidden; }
  .rail { width:44px; flex:none; writing-mode:vertical-rl; text-transform:uppercase; font-weight:600; letter-spacing:.07em; height:100%; }
  .menu { position:absolute; right:12px; top:44px; z-index:20; display:grid; padding:8px; background:var(--surface-2); border:1px solid var(--border-strong); }
  .menu button { text-align:left; border:0; }
</style>
