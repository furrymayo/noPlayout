<script lang="ts">
  import { untrack } from 'svelte';
  import { toastVariableError } from '../lib/variable-errors.ts';
  import { ApiError, createVariable, updateVariable } from '../lib/api.ts';
  import type { VariableDraft, VariableType, VariableView } from '../lib/types.ts';
  import { variables } from '../lib/variables.svelte.ts';
  import { clockDisplay } from '../lib/variable-format.ts';
  import { store } from '../lib/store.svelte.ts';
  import { variablesW as V } from '../wording/variables.ts';
  import { settings as S } from '../wording/settings.ts';
  import { datasourcesW as W } from '../wording/datasources.ts';
  import Modal from '../playout/Modal.svelte';
  import { parseTime } from './model.ts';
  let { variable = null, onclose }: { variable?: VariableView | null; onclose: () => void } = $props();
  const initial = untrack(() => variable);
  let name = $state(initial?.name ?? ''), subLabel = $state(initial?.subLabel ?? '');
  let type = $state<VariableType>(initial?.type ?? 'number');
  let start = $state(initial && initial.type !== 'clock' ? String(initial.start) : '0');
  let min = $state(initial?.type === 'number' ? String(initial.min ?? '') : '');
  let max = $state(initial?.type === 'number' ? String(initial.max ?? '') : '');
  let steps = $state(initial?.type === 'number' ? initial.steps.map(String) : ['-1', '1', '2', '3']);
  let quick = $state(initial?.type === 'text' ? [...initial.quickValues] : [] as string[]);
  let direction = $state(initial?.type === 'clock' ? initial.direction : 'down');
  let resets = $state(initial?.type === 'clock' ? initial.resetValuesMs.map(ms => clockDisplay(ms, 'down', false)) : ['20:00']);
  let follows = $state(initial?.type === 'clock' ? initial.follows ?? '' : '');
  let tenthsOverride = $state<boolean | null>(null);
  const tenths = $derived(tenthsOverride ?? (initial?.type === 'clock' ? initial.tenthsUnderMinute : (parseTime(resets[0] ?? '') ?? 0) > 60000));
  let inPlayout = $state(initial?.inPlayout ?? true);
  let error = $state(''), busy = $state(false);
  const linked = $derived(!!variable && !!store.document?.items.some(i => Object.values(i.links).some(l => l.variableId === variable?.id)));
  async function save() {
    if (busy) return;
    const common = { name, subLabel: subLabel || null, inPlayout };
    let body: VariableDraft;
    if (type === 'number') body = { ...common, type, start: Number(start), min: min === '' ? null : Number(min), max: max === '' ? null : Number(max), steps: steps.map(Number) };
    else if (type === 'text') body = { ...common, type, start, quickValues: [...quick] };
    else if (type === 'yesNo') body = { ...common, type, start: start === 'true' };
    else {
      const ms = resets.map(parseTime);
      if (ms.some(v => v === null)) { error = V.TIME_ERROR; return; }
      body = { ...common, type, direction, resetValuesMs: ms as number[], follows: follows || null, tenthsUnderMinute: tenths };
    }
    busy = true; error = '';
    try { if (variable) await updateVariable(variable.remoteName, body); else await createVariable(body); onclose(); }
    catch (e) { if (toastVariableError(e, variable?.name ?? name)) return; if (e instanceof ApiError) error = e.errors[0]?.message ?? e.title; }
    finally { busy = false; }
  }
</script>
<Modal title={variable ? W.EDIT_TITLE(variable.name) : W.NEW_TITLE} {onclose} onenter={save} width={720} testid="variable-dialog">
  <div class="form">
    <label>{W.NAME}<input bind:value={name} maxlength="60" /></label>
    <details><summary>{S.ADVANCED}</summary><label>{W.SUB_LABEL}<input bind:value={subLabel} maxlength="60" placeholder={W.SUB_LABEL_PLACEHOLDER} /></label></details>
    <div>{W.TYPE}</div><div class="types">
      {#each ['number', 'text', 'yesNo', 'clock'] as t}<button type="button" class:chosen={type === t} disabled={linked} title={linked ? W.TYPE_LOCKED : undefined} onclick={() => { type = t as VariableType; start = t === 'yesNo' ? 'false' : t === 'text' ? '' : '0'; }}><b>{V.TYPES[t as VariableType]}</b><small>{W.TYPE_HELP[t as VariableType]}</small></button>{/each}
    </div>
    {#if linked}<small>{W.TYPE_LOCKED}</small>{/if}
    {#if type === 'number'}
      <div class="columns"><label>{W.START}<input bind:value={start} inputmode="numeric" /></label><label>{W.LOWEST}<input bind:value={min} placeholder={W.NO_LIMIT} inputmode="numeric" /></label><label>{W.HIGHEST}<input bind:value={max} placeholder={W.NO_LIMIT} inputmode="numeric" /></label></div>
      <div>{W.BUTTONS}</div><div class="steps">{#each steps as _, i (i)}<input aria-label={`${W.BUTTONS} ${i + 1}`} bind:value={steps[i]} /><button aria-label={W.DELETE_BUTTON} onclick={() => steps = steps.filter((_, j) => j !== i)}>✕</button>{/each}<button disabled={steps.length >= 8} onclick={() => steps = [...steps, '1']}>{W.ADD_STEP}</button></div>
    {:else if type === 'text'}
      <label>{W.START}<input bind:value={start} /></label><div>{W.QUICK}</div>
      <div class="steps">{#each quick as _, i (i)}<input aria-label={`${W.QUICK} ${i + 1}`} bind:value={quick[i]} /><button aria-label={W.DELETE_BUTTON} onclick={() => quick = quick.filter((_, j) => j !== i)}>✕</button>{/each}<button disabled={quick.length >= 12} onclick={() => quick = [...quick, '']}>{W.ADD}</button></div>
    {:else if type === 'yesNo'}
      <label>{W.START}<select bind:value={start}><option value="false">{V.NO}</option><option value="true">{V.YES}</option></select></label>
    {:else}
      <div class="columns"><label><input type="radio" bind:group={direction} value="down" />{W.DOWN}</label><label><input type="radio" bind:group={direction} value="up" />{W.UP}</label></div>
      <label>{W.RESET_VALUE}<input bind:value={resets[0]} /></label><div>{W.MORE_RESETS}</div>
      <div class="steps">{#each resets.slice(1) as _, j (j)}<input aria-label={W.MORE_RESETS} bind:value={resets[j + 1]} /><button aria-label={W.DELETE_BUTTON} onclick={() => resets = resets.filter((_, i) => i !== j + 1)}>✕</button>{/each}<button disabled={resets.length >= 8} onclick={() => resets = [...resets, '20']}>{W.ADD}</button></div>
      <label>{W.FOLLOWS}<select bind:value={follows}><option value="">{W.NONE}</option>{#each variables.items.filter(v => v.type === 'clock' && !v.follows && v.id !== variable?.id && !variables.items.some(f => f.type === 'clock' && f.follows === variable?.id)) as leader}<option value={leader.id}>{leader.name}</option>{/each}</select></label>
      <label><input type="checkbox" checked={tenths} onchange={(e) => tenthsOverride = e.currentTarget.checked} />{W.TENTHS}</label><p>{W.CLOCK_HELP}</p>
    {/if}
    <label><input type="checkbox" bind:checked={inPlayout} />{W.IN_PLAYOUT}</label>
    {#if error}<p class="error" role="alert">● {error}</p>{/if}
  </div>
  {#snippet buttons()}<button onclick={onclose}>{W.CANCEL}</button><button class="primary" disabled={busy} onclick={save}>{variable ? W.SAVE : W.CREATE}</button>{/snippet}
</Modal>
<style>
  :global([data-testid=variable-dialog]) { top:50%; max-height:calc(100vh - 48px); }
  .form { display:grid; gap:10px; max-height:calc(100vh - 200px); overflow:auto; } label { display:block; color:var(--text-2); font-size:13px; } label input:not([type=checkbox]):not([type=radio]), select { display:block; width:100%; margin-top:5px; } input[type=checkbox],input[type=radio] { accent-color:var(--focus); }
  .types,.columns { display:flex; gap:12px; } .columns label { flex:1; } .types button { flex:1; height:auto; padding:12px; text-align:left; } .types small { display:block; margin-top:6px; color:var(--text-3); font-size:12px; } .chosen { border-color:var(--focus); } .steps { display:flex; gap:4px; flex-wrap:wrap; } .steps input { width:76px; } p { font-size:13px; color:var(--text-2); } .error { color:var(--error); }
</style>
